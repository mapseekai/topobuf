#!/usr/bin/env python3
"""Independent CLI regressions for schema, CRS and bounded streaming."""
import argparse
import json
import struct
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/topobuf')
    binary = parser.parse_args().binary.resolve()
    calls = []
    def run(*args, ok=True):
        result = subprocess.run([str(binary), *map(str,args)], capture_output=True, text=True, timeout=60)
        calls.append({'args':list(map(str,args)), 'exit':result.returncode, 'expected_success':ok})
        assert (result.returncode==0)==ok, (args,result.stdout,result.stderr)
        return result
    def inspect(path):
        return json.loads(run('inspect',path,'--verify').stdout)['metadata']
    with tempfile.TemporaryDirectory(prefix='topobuf-cli-repairs-') as directory:
        d = Path(directory)
        native = {'type':'FeatureCollection','topobuf:name':'native','topobuf:dimensions':3,
                  'topobuf:wkt':'LOCAL_CS["grid"]','topobuf:metadata':{'origin':'input'},
                  'topobuf:layers':[{'name':'p','geometry_type':1},{'name':'empty','geometry_type':5}],
                  'topobuf:schemas':{'p':{'id_type':3,'properties':[{'name':'v','type':4}]},'empty':{'id_type':0,'properties':[]}},
                  'features':[{'type':'Feature','id':7,'topobuf:layer':'p','properties':{'v':None},'geometry':{'type':'Point','coordinates':[1.25,-0.0,3.5]}}]}
        source=d/'native.json';source.write_text(json.dumps(native)+'\n')
        a=d/'a.topobuf';b=d/'b.topobuf'
        run('encode',source,a,'--from','geojson')
        run('encode',source,b,'--from','geojson-ndjson')
        assert inspect(a)==inspect(b), 'NDJSON lost CRS or schema'
        records=d/'records.ndjson'
        run('decode',a,records,'--to','ewkb-ndjson')
        header=json.loads(records.read_text().splitlines()[0])
        assert header['type']=='TopoBufContext'
        again=d/'again.topobuf'
        run('encode',records,again,'--from','ewkb-ndjson')
        assert inspect(a)==inspect(again), 'context roundtrip changed metadata'
        top=d/'empty.topojson'
        native['features']=[]
        source2=d/'empty.json';source2.write_text(json.dumps(native))
        empty=d/'empty.topobuf';run('encode',source2,empty)
        run('decode',empty,top,'--to','topojson')
        empty2=d/'empty2.topobuf';run('encode',top,empty2)
        assert inspect(empty)==inspect(empty2), 'empty XYZ topology lost context'
        bad=d/'decimal.json'
        bad.write_text('{"type":"Feature","geometry":{"type":"Point","coordinates":[1,2]},"properties":{"v":12345678901234567890.12345678}}')
        protected=d/'protected.topobuf';protected.write_bytes(b'KEEP')
        run('encode',bad,protected,'--force',ok=False)
        assert protected.read_bytes()==b'KEEP'
        raw=d/'custom.ewkb'
        original=struct.pack('<BIIdd',1,0x20000001,910001,1.23456789012345,-0.0)
        raw.write_bytes(original);custom=d/'custom.topobuf'
        run('encode',raw,custom)
        assert inspect(custom)['crs']['epsg']==0
        assert inspect(custom)['crs']['source_srid']==910001
        run('decode',custom,d/'wrong.geojson',ok=False)
        run('decode',custom,d/'back.ewkb','--to','ewkb')
        assert (d/'back.ewkb').read_bytes()==original
        assigned=d/'assigned.topobuf';run('encode',raw,assigned,'--epsg',4326)
        run('decode',assigned,d/'assigned.geojson')
        # Inferred schemas may vary per JSON row; only the global inference is binding.
        rows=[{'type':'Feature','id':i,'geometry':{'type':'Point','coordinates':[i+0.5,2]},'properties':{'v':None if i==0 else i}} for i in range(10)]
        lines=d/'points.ndjson';lines.write_text(''.join(json.dumps(r)+'\n' for r in rows))
        points=d/'points.topobuf';run('encode',lines,points,'--from','geojson-ndjson','--chunk-features',1)
        assert inspect(points)['layers'][0]['properties'][0]['type']==4
        stream=d/'stream.ndjson'
        run('decode',points,stream,'--to','ewkb-ndjson','--max-features',1)
        records=[json.loads(s) for s in stream.read_text().splitlines()]
        assert len(records)==11 and records[0]['type']=='TopoBufContext'
        run('decode',points,d/'stream.geojson','--max-features',1)
        assert len(json.loads((d/'stream.geojson').read_text())['features'])==10
        run('decode',points,d/'one.wkb','--to','wkb','--feature-index',9,'--max-features',1)
        assert struct.unpack('<BIdd',(d/'one.wkb').read_bytes())==(1,1,9.5,2.0)
        run('decode',points,d/'whole.topojson','--to','topojson','--max-features',1,ok=False)
        # A conflicting context must fail, not silently replace earlier metadata.
        conflict=d/'conflict.ndjson'
        conflict.write_text(stream.read_text()+json.dumps(records[0])+'\n')
        run('encode',conflict,d/'conflict.topobuf','--from','ewkb-ndjson',ok=False)
    report={'passed':len(calls),'failed':0,'calls':calls}
    (ROOT/'out').mkdir(exist_ok=True)
    (ROOT/'out/repairs-report.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps({'passed':len(calls),'failed':0}))

if __name__=='__main__':
    main()
