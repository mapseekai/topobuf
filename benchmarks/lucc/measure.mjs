import fs from 'node:fs';
import {fingerprint} from './fingerprint.mjs';
import { performance } from 'node:perf_hooks';
import { openView, materialize, initTopoBuf } from './readers.mjs';
const [format, path, output, repeatText='7'] = process.argv.slice(2);
const repeats=Number(repeatText);
if(format.startsWith('topobuf')) await initTopoBuf({module_or_path:fs.readFileSync(new URL('../../packages/topobuf-js/wasm/topobuf_wasm_bg.wasm',import.meta.url))});
let readBuffer;
const readTimes=[];
for(let i=0;i<9;i++) {
  readBuffer=undefined; global.gc?.(); const t=performance.now();
  readBuffer=fs.readFileSync(path); const elapsed=performance.now()-t;
  if(i>=2) readTimes.push(elapsed);
}
const bytes=readBuffer; const timings=[]; let native, features;
for(let i=0;i<repeats+2;i++) {
  native=undefined; features=undefined; global.gc?.();
  const t=performance.now(); native=await openView(format,bytes); const t1=performance.now();
  features=materialize(format,native); const t2=performance.now();
  if(features.length!==9384) throw new Error('Feature count mismatch: '+features.length);
  const heap=process.memoryUsage();
  if(i>=2) timings.push({view_ms:t1-t,materialize_ms:t2-t1,full_ready_ms:t2-t,heap_used_bytes:heap.heapUsed,rss_bytes:heap.rss});
}
const peakRss=process.resourceUsage().maxRSS*1024;
const digest=fingerprint(features);
const stats=values=>({median:quantile(values,.5),p95:quantile(values,.95),min:Math.min(...values),max:Math.max(...values)});
const result={format,file:path,bytes:bytes.length,repeats,warmups:2,read_ms:stats(readTimes),view_ms:stats(timings.map(x=>x.view_ms)),full_ready_ms:stats(timings.map(x=>x.full_ready_ms)),peak_rss_bytes:peakRss,timings,readTimes,...digest};
fs.writeFileSync(output,JSON.stringify(result,null,2)); console.log(JSON.stringify(result));
function quantile(v,q){const a=[...v].sort((a,b)=>a-b);const p=(a.length-1)*q,i=Math.floor(p);return a[i]+(a[Math.min(i+1,a.length-1)]-a[i])*(p-i);}