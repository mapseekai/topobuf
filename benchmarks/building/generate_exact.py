from pathlib import Path
import subprocess, json, re, time, gzip
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'out/benchmark-building'
records=json.loads((OUT/'encoding.json').read_text())
records=[r for r in records if r['format']!='topojson-exact']
target=OUT/'topojson-exact.topojson'
command=[str(ROOT/'target/release/examples/building_topojson'),str(OUT/'building.geojson'),str(target)]
for iteration in range(3):
 target.unlink(missing_ok=True)
 start=time.perf_counter()
 process=subprocess.run(['/usr/bin/time','-l',*command],capture_output=True,text=True,timeout=300)
 elapsed=(time.perf_counter()-start)*1000
 (OUT/f'topojson-exact-encode-{iteration}.log').write_text(process.stdout+'\n'+process.stderr)
 if process.returncode:raise RuntimeError(process.stderr)
 peak=re.search(r'(\d+)\s+maximum resident set size',process.stderr)
 records.append({'format':'topojson-exact','iteration':iteration,'wall_ms':elapsed,
  'peak_rss_bytes':int(peak[1]),'bytes':target.stat().st_size,'file':str(target),'command':command})
 print('topojson-exact',iteration,elapsed,target.stat().st_size,flush=True)
(OUT/'encoding.json').write_text(json.dumps(records,indent=2))
payload=target.read_bytes(); compressed=gzip.compress(payload,compresslevel=6,mtime=0)
(OUT/(target.name+'.gz')).write_bytes(compressed)
sizes=[r for r in json.loads((OUT/'sizes.json').read_text()) if r['format']!='topojson-exact']
sizes.append({'format':'topojson-exact','file':str(target),'bytes':len(payload),'gzip6_bytes':len(compressed)})
(OUT/'sizes.json').write_text(json.dumps(sizes,indent=2))
