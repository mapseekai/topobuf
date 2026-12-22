"""Compare each decoded EWKB record to the corresponding source row by ID."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

WKB_TYPES = ['', 'Point', 'LineString', 'Polygon', 'MultiPoint', 'MultiLineString', 'MultiPolygon']


def catalog(path):
    info = json.loads(subprocess.check_output(['topobuf', 'inspect', path]))
    meta = info['metadata']
    assert meta['crs']['epsg'] == meta['crs']['source_srid'] == 4326
    digest = hashlib.sha256()
    with path.open('rb') as source:
        for entry in info['index']['entries']:
            source.seek(entry['offset'])
            digest.update(source.read(entry['length']))
    return meta['layers'], digest.hexdigest()


def check(table, count):
    source = Path(table+'.ndjson')
    offsets = [0]
    with source.open('rb') as f:
        for line in f:
            offsets.append(offsets[-1]+len(line))
    assert len(offsets) == count+1
    for mode in ['spatial', 'layer', 'sequential']:
        path = Path(f'{table}.postgis.{mode}.topobuf')
        schema, frames = catalog(path)
        assert (schema, frames) == catalog(Path(f'{table}.ndjson.{mode}.topobuf'))
        stats = json.loads(subprocess.check_output(['arc_stats', path]))
        dest = Path(f'{table}.decoded')
        subprocess.run(['topobuf', 'decode', path, dest, '--to', 'ewkb-ndjson', '--force'], check=True)
        seen = bytearray(count+1)
        with dest.open('rb') as result, source.open('rb') as f:
            assert json.loads(next(result))['type'] == 'TopoBufContext'
            for line in result:
                row = json.loads(line)
                i = row['id']
                assert 1 <= i <= count and not seen[i]
                seen[i] = 1
                f.seek(offsets[i-1])
                old = json.loads(f.readline())
                assert old['id'] == i and old['properties'] == row['properties']
                assert old['ewkb'] == row['wkb'], (table, mode, i)
                assert old['ewkb'][:2] == '01'  # little endian, 2D
                assert row['layer'] == 'default/'+WKB_TYPES[int(old['ewkb'][2:4], 16)]
        assert sum(seen) == count
        print(json.dumps(dict(table=table, mode=mode, checked=count,
                              frames_sha256=frames, **stats)), flush=True)


if __name__ == '__main__':
    for name in sys.argv[1:] or ['features', 'segments']:
        check(name, dict(features=115004, segments=1375851)[name])
