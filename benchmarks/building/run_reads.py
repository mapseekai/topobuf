"""Run each format in its own Node process, serially (no competing benchmark jobs)."""
from pathlib import Path
import subprocess, json, random, os
ROOT=Path(__file__).resolve().parents[2]
OUT=ROOT/'out/benchmark-building'
formats={
 'original':os.environ.get('TOPOBUF_BENCH_SOURCE','/Users/zhang/Desktop/测试数据/building.geojson'),
 'geojson':str(OUT/'building.geojson'), 'topojson':str(OUT/'building.topojson'), 'topojson-exact':str(OUT/'topojson-exact.topojson'),
 'flatgeobuf':str(OUT/'flatgeobuf.fgb'), 'flatgeobuf-noindex':str(OUT/'flatgeobuf-noindex.fgb'),
 'geoarrow':str(OUT/'geoarrow.arrow'), 'topobuf-none':str(OUT/'topobuf-none.topobuf'),
 'topobuf-zstd':str(OUT/'topobuf-zstd.topobuf'), 'topobuf-brotli':str(OUT/'topobuf-brotli.topobuf'),
 'topobuf-gzip':str(OUT/'topobuf-gzip.topobuf')}
order=list(formats); random.Random(20260928).shuffle(order)
results=[]
for name in order:
 output=OUT/f'{name}-read.json'
 command=['node','--expose-gc','--max-old-space-size=4096',str(ROOT/'benchmarks/building/measure.mjs'),name,formats[name],str(output),'7']
 with (OUT/f'{name}-read.log').open('w') as log:
  process=subprocess.run(command,cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,timeout=300)
 if process.returncode:
  print('FAILED',name,(OUT/f'{name}-read.log').read_text()[-4000:],flush=True)
  continue
 result=json.loads(output.read_text());results.append(result)
 print(name,'view',round(result['view_ms']['median'],2),'full',round(result['full_ready_ms']['median'],2),'digest',result['canonical_sha256'],flush=True)
 (OUT/'node-results.json').write_text(json.dumps(results,indent=2))
baseline=next(r['canonical_sha256'] for r in results if r['format']=='original')
print('VALIDATION', {r['format']:r['canonical_sha256']==baseline for r in results},flush=True)
