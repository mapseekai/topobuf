from pathlib import Path
import subprocess,json
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'out/benchmark-lucc'
for name in ['flatgeobuf','flatgeobuf-noindex']:
    output=OUT/(name+'-read.json')
    args=['node','--expose-gc','--max-old-space-size=4096','benchmarks/lucc/measure.mjs',name,str(OUT/(name+'.fgb')),str(output),'7']
    with (OUT/(name+'-read.log')).open('w') as log:
        subprocess.run(args,cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=300)
    rows=json.loads((OUT/'node-results.json').read_text())
    rows=[r for r in rows if r['format']!=name]+[json.loads(output.read_text())]
    (OUT/'node-results.json').write_text(json.dumps(rows,indent=2))
    print(name,json.loads(output.read_text())['canonical_sha256'],flush=True)
with (OUT/'topojson-diagnosis.log').open('w') as log:
    subprocess.run(['node','--max-old-space-size=4096','benchmarks/lucc/diagnose_topojson.mjs'],cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=300)
print((OUT/'topojson-diagnosis.log').read_text(),flush=True)
with (OUT/'browser.log').open('w') as log:
    subprocess.run(['node','benchmarks/lucc/browser.mjs'],cwd=ROOT,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=600)
print((OUT/'browser.log').read_text(),flush=True)
