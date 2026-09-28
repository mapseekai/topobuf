#!/usr/bin/env python3
# Exercise the actual release CLI with disposable files; standard-library only.
from __future__ import annotations
import argparse
import json
import struct
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/topobuf')
    args = parser.parse_args()
    binary = args.binary.resolve()
    if not binary.is_file():
        raise SystemExit('Build first: cargo build --release --workspace')
    calls: list[dict] = []
    def run(*argv: object, ok: bool = True) -> subprocess.CompletedProcess[str]:
        command = [str(binary), *(str(a) for a in argv)]
        result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, timeout=60)
        calls.append({'command': [str(a) for a in argv], 'exit_code': result.returncode, 'expected_success': ok})
        if (result.returncode == 0) != ok:
            raise AssertionError(f'{command}\n{result.stdout}\n{result.stderr}')
        return result
    def read(path: Path):
        return json.loads(path.read_text())
    def semantic(features: list[dict]) -> list[dict]:
        return [{k: f[k] for k in ('id','properties','geometry') if k in f} for f in features]
    with tempfile.TemporaryDirectory(prefix='topobuf-cli-smoke-') as temporary:
        d = Path(temporary)
        source = ROOT/'examples/adjacent.geojson'
        expected = read(source)['features']
        for codec in ('none','gzip','brotli','zstd'):
            file = d/f'{codec}.topobuf'
            output = d/f'{codec}.geojson'
            run('encode', source, file, '--compression', codec, '--chunk-features', 1)
            report = json.loads(run('validate', file).stdout)
            assert report['features'] == 2
            run('inspect', file, '--verify')
            run('decode', file, output)
            assert semantic(read(output)['features']) == semantic(expected)
        file = d/'zstd.topobuf'
        run('decode', file, d/'selected.geojson', '--bbox', '1.1,0.1,1.9,0.9')
        assert [f['id'] for f in read(d/'selected.geojson')['features']] == [2]
        run('decode', file, d/'polygons.topojson', '--to', 'topojson')
        run('encode', d/'polygons.topojson', d/'re.topobuf', '--srid', 4326)
        run('decode', d/'re.topobuf', d/'re.geojson')
        assert semantic(read(d/'re.geojson')['features']) == semantic(expected)
        point = d/'point.topobuf'
        run('encode', ROOT/'examples/point.ewkb.hex', point, '--from', 'ewkb-hex')
        run('decode', point, d/'point.ewkb', '--to', 'ewkb', '--big-endian')
        assert struct.unpack('>BIIdd',(d/'point.ewkb').read_bytes())==(0,0x20000001,4326,1.,2.)
        run('decode', point, d/'point.wkb', '--to', 'wkb')
        assert struct.unpack('<BIdd',(d/'point.wkb').read_bytes())==(1,1,1.,2.)
        run('encode', ROOT/'examples/point.wkb', d/'from-wkb.topobuf', '--srid',4326)
        run('validate', d/'from-wkb.topobuf')
        run('encode', ROOT/'examples/records.ndjson', d/'records.topobuf', '--from','ewkb-ndjson','--chunk-features',1)
        run('decode', d/'records.topobuf', d/'records.ndjson', '--to','ewkb-ndjson')
        all_records=[json.loads(line) for line in (d/'records.ndjson').read_text().splitlines()]
        assert all_records[0]['type']=='TopoBufContext'
        records=all_records[1:]
        assert records[0]['id']==18446744073709551615
        assert all(row['layer']=='points' for row in records)
        assert records[1]['wkb'] is None
        run('encode', d/'records.ndjson', d/'records2.topobuf', '--from','ewkb-ndjson')
        run('decode', d/'records2.topobuf', d/'records2.ndjson', '--to','ewkb-ndjson')
        assert [json.loads(line) for line in (d/'records2.ndjson').read_text().splitlines()]==all_records
        run('encode', ROOT/'examples/xyz.topojson', d/'xyz.topobuf', '--srid',4326)
        run('decode', d/'xyz.topobuf', d/'xyz.geojson')
        xyz=read(d/'xyz.geojson')['features']
        assert xyz[0]['geometry']['coordinates']==[[100.,20.,10.],[101.,20.,11.],[101.,21.,12.]]
        assert xyz[1]['geometry']['coordinates']==list(reversed(xyz[0]['geometry']['coordinates']))
        run('decode', d/'xyz.topobuf', d/'xyz.topojson', '--to','topojson')
        run('encode', d/'xyz.topojson', d/'xyz2.topobuf')
        run('validate', d/'xyz2.topobuf')
        before=file.read_bytes()
        run('encode', source, file, ok=False)
        assert file.read_bytes()==before
        bad=d/'bad.wkb';bad.write_bytes(b'\x01\x02')
        run('encode', bad, file, '--force', ok=False)
        assert file.read_bytes()==before
        run('encode', ROOT/'examples/point.ewkb', d/'conflict.topobuf', '--srid',3857,ok=False)
        assert not (d/'conflict.topobuf').exists()
        run('decode', d/'records.topobuf', d/'null.wkb','--to','wkb','--feature-index',1,ok=False)
        run('encode', source, d/'invalid.topobuf','--from','unsupported',ok=False)
        run('encode', source, d/'invalid-type.topobuf','--geometry-type','curve',ok=False)
    report={'passed':len(calls),'failed':0,'calls':calls}
    out=ROOT/'out';out.mkdir(exist_ok=True)
    (out/'smoke-report.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({'passed':len(calls),'failed':0,'report':str(out/'smoke-report.json')}))

if __name__ == '__main__':
    main()
