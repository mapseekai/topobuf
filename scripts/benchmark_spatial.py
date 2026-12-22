"""Compare release CLIs on repeatable, spatially mixed and ordered GeoJSON."""
import argparse
import json
from pathlib import Path
import random
from statistics import median
import struct
import subprocess
import tempfile
import time

VIEW = (120.042, 30.042, 120.048, 30.048)


def features(kind):
    rng = random.Random(56)
    rows = []
    for i in range(128 * 128):
        x, y = i % 128, i // 128

        def pos(a, b):
            return [120.0 + a * 0.001, 30.0 + b * 0.001]

        if kind == 'points':
            coords = pos(x + rng.random(), y + rng.random()) + [rng.uniform(0, 1000)]
            shape = 'Point'
        else:
            coords = [[pos(x, y), pos(x+1, y), pos(x+1, y+1), pos(x, y+1), pos(x, y)]]
            shape = 'Polygon'
        rows.append(dict(type='Feature', id=i, properties={'zone': i % 11},
                         geometry=dict(type=shape, coordinates=coords)))
    if kind != 'ordered':
        random.Random(42).shuffle(rows)
    return rows


def exact(value):
    if isinstance(value, list):
        return tuple(map(exact, value))
    return struct.pack('<d', value)


def record(row):
    return row['properties'], row['geometry']['type'], exact(row['geometry']['coordinates'])


def run(binary, *args):
    start = time.perf_counter_ns()
    subprocess.run([binary, *args], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=True)
    return (time.perf_counter_ns() - start) / 1e6


def benchmark(opts, directory, kind):
    rows = features(kind)
    source = directory / (kind + '.geojson')
    source.write_text(json.dumps(dict(type='FeatureCollection', features=rows), separators=(',', ':')))
    expected = {row['id']: record(row) for row in rows}
    # All grid boxes intersecting the viewport, including touching edges.
    inside = set()
    for row in rows:
        coords = row['geometry']['coordinates']
        vertices = [coords] if kind == 'points' else coords[0]
        xs, ys = zip(*(p[:2] for p in vertices))
        if min(xs) <= VIEW[2] and max(xs) >= VIEW[0] and min(ys) <= VIEW[3] and max(ys) >= VIEW[1]:
            inside.add(row['id'])
    configs = [
        ('baseline', opts.before, []),
        ('auto', opts.after, ['--partition', 'sequential', '--compression', 'auto-zstd']),
        ('sort', opts.after, ['--spatial-sort']),
        ('both', opts.after, ['--spatial-sort', '--compression', 'auto-zstd']),
    ]
    samples = {name: [] for name, _, _ in configs}
    for iteration in range(opts.runs + 1):
        for name, binary, flags in configs:
            data = directory / (name + '.topobuf')
            full = directory / 'full.json'
            part = directory / 'part.json'
            write = run(binary, 'encode', source, data, '--force', '--chunk-features', '512', *flags)
            read = run(binary, 'decode', data, full, '--force')
            view = run(binary, 'decode', data, part, '--force', '--bbox', ','.join(map(str, VIEW)))
            if iteration == 0:
                decoded = json.loads(full.read_text())['features']
                if len(decoded) != len(rows) or {r['id']: record(r) for r in decoded} != expected:
                    raise AssertionError((kind, name, 'round trip'))
                hits = json.loads(part.read_text())['features']
                ids = {r['id'] for r in hits}
                if not inside or not inside <= ids:
                    raise AssertionError((kind, name, 'missing viewport features'))
                catalog = json.loads(subprocess.check_output([binary, 'inspect', data, '--verify']))
                raw = data.read_bytes()
                split = sum(raw[e['offset'] + 4] == 4 for e in catalog['index']['entries'])
                print(kind, name, len(raw), 'bytes, candidate rows', len(hits),
                      'shuffled chunks', split, flush=True)
            else:
                samples[name].append((write, read, view))
        configs.append(configs.pop(0))
    print(kind, "samples ms", json.dumps(samples), flush=True)
    for name, times in samples.items():
        print(kind, name, 'median ms (encode, decode, bbox)',
              [round(median(col), 2) for col in zip(*times)], flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('before', type=Path)
    parser.add_argument('--after', type=Path, default=Path('target/release/topobuf'))
    parser.add_argument('--runs', type=int, default=5)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        for dataset in ['points', 'polygons', 'ordered']:
            benchmark(options, Path(tmp), dataset)
