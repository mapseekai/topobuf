"""Generate lossless comparison fixtures; only writes beneath out/benchmark-lucc."""
from pathlib import Path
import subprocess, json, time, re, gzip, statistics, os
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'out/benchmark-lucc'
SOURCE = Path(os.environ.get('TOPOBUF_BENCH_SOURCE', '/Users/zhang/Desktop/测试数据/lucc.geojson'))
OUT.mkdir(parents=True, exist_ok=True)
records = json.loads((OUT/'encoding.json').read_text()) if (OUT/'encoding.json').exists() else []
def run(name, output, command, repeats=3):
    if sum(r['format']==name for r in records)>=repeats and output.exists():
        return
    for iteration in range(repeats):
        assert output.parent == OUT and output != SOURCE
        output.unlink(missing_ok=True)
        start = time.perf_counter()
        p = subprocess.run(['/usr/bin/time', '-l', *map(str, command)], cwd=ROOT,
                           capture_output=True, text=True, timeout=600)
        elapsed = (time.perf_counter() - start) * 1000
        (OUT / f'{name}-encode-{iteration}.log').write_text(p.stdout + '\n' + p.stderr)
        if p.returncode: raise RuntimeError(f'{name}: {p.stderr[-4000:]}')
        match = re.search(r'(\d+)\s+maximum resident set size', p.stderr)
        records.append({'format': name, 'iteration': iteration, 'wall_ms': elapsed,
                        'peak_rss_bytes': int(match[1]) if match else None,
                        'file': str(output), 'bytes': output.stat().st_size, 'command': list(map(str, command))})
        (OUT/'encoding.json').write_text(json.dumps(records, indent=2))
        print(name, iteration, round(elapsed, 1), output.stat().st_size, flush=True)
compact = OUT/'lucc.geojson'
run('geojson', compact, ['node', '--max-old-space-size=4096', ROOT/'benchmarks/lucc/convert.mjs', 'geojson', SOURCE, compact])
run('topojson', OUT/'lucc.topojson', ['node', '--max-old-space-size=4096', ROOT/'benchmarks/lucc/convert.mjs', 'topojson', compact, OUT/'lucc.topojson'])
for indexed in (True, False):
    name = 'flatgeobuf' if indexed else 'flatgeobuf-noindex'
    target = OUT/(name + '.fgb')
    run(name, target, ['ogr2ogr', '-f', 'FlatGeobuf', target, compact,
        '-nln', 'lucc', '-lco', 'SPATIAL_INDEX=' + ('YES' if indexed else 'NO')])
for compression in ('NONE', 'ZSTD'):
    name = 'geoarrow' if compression == 'NONE' else 'geoarrow-zstd'
    target = OUT/(name + '.arrow')
    run(name, target, ['ogr2ogr', '--config', 'OGR_ARROW_ALLOW_ALL_DIMS', 'YES', '-f', 'Arrow', target, compact,
        '-nln', 'lucc', '-lco', 'FORMAT=FILE', '-lco', 'GEOMETRY_ENCODING=GEOARROW',
        '-lco', 'COMPRESSION=' + compression, '-lco', 'BATCH_SIZE=10000'])
for compression in ('none', 'zstd', 'gzip', 'brotli'):
    name = 'topobuf-' + compression
    target = OUT/(name + '.topobuf')
    run(name, target, [ROOT/'target/release/examples/lucc_encode', compression, compact, target])
run('topojson-exact', OUT/'topojson-exact.topojson', [ROOT/'target/release/examples/lucc_encode', 'topojson', compact, OUT/'topojson-exact.topojson'])
sizes = []
for name in dict.fromkeys(r['format'] for r in records):
    row = next(r for r in records if r['format'] == name)
    command = row['command']
    path = Path(row['file'])
    payload = path.read_bytes()
    gz = gzip.compress(payload, compresslevel=6, mtime=0)
    (OUT/(path.name+'.gz')).write_bytes(gz)
    sizes.append({'format':name,'file':str(path),'bytes':len(payload),'gzip6_bytes':len(gz)})
(OUT/'sizes.json').write_text(json.dumps(sizes, indent=2))
print('GENERATION_COMPLETE', flush=True)
