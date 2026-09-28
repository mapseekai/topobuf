import fs from 'node:fs';
import crypto from 'node:crypto';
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
  if(features.length!==251014) throw new Error('Feature count mismatch: '+features.length);
  const heap=process.memoryUsage();
  if(i>=2) timings.push({view_ms:t1-t,materialize_ms:t2-t1,full_ready_ms:t2-t,heap_used_bytes:heap.heapUsed,rss_bytes:heap.rss});
}
const peakRss=process.resourceUsage().maxRSS*1024;
const digest=fingerprint(features);
const stats=values=>({median:quantile(values,.5),p95:quantile(values,.95),min:Math.min(...values),max:Math.max(...values)});
const result={format,file:path,bytes:bytes.length,repeats,warmups:2,read_ms:stats(readTimes),view_ms:stats(timings.map(x=>x.view_ms)),full_ready_ms:stats(timings.map(x=>x.full_ready_ms)),peak_rss_bytes:peakRss,timings,readTimes,...digest};
fs.writeFileSync(output,JSON.stringify(result,null,2)); console.log(JSON.stringify(result));
function quantile(v,q){const a=[...v].sort((a,b)=>a-b);const p=(a.length-1)*q,i=Math.floor(p);return a[i]+(a[Math.min(i+1,a.length-1)]-a[i])*(p-i);}
function fingerprint(input){
  const ordered=[...input].sort((a,b)=>a.properties.fid-b.properties.fid);
  const hash=crypto.createHash('sha256'), buf=Buffer.allocUnsafe(65536);let pos=0,vertices=0,rings=0,polygons=0,negativeZeros=0;
  const flush=()=>{if(pos){hash.update(buf.subarray(0,pos));pos=0;}};
  const u32=v=>{if(pos+4>buf.length)flush();buf.writeUInt32LE(v,pos);pos+=4;};
  const f64=v=>{if(pos+8>buf.length)flush();buf.writeDoubleLE(v,pos);pos+=8;};
  u32(ordered.length);
  for(const feature of ordered){
    if(feature.geometry.type!=='MultiPolygon')throw new Error('Geometry type changed');
    const props=feature.properties;
    if(Object.keys(props).sort().join(',')!=='fid,height')throw new Error('Attribute keys changed: '+Object.keys(props));
    f64(Number(props.fid));f64(Number(props.height));
    const parts=feature.geometry.coordinates;u32(parts.length);polygons+=parts.length;
    for(const poly of parts){u32(poly.length);rings+=poly.length;
      for(const ring of poly){u32(ring.length);vertices+=ring.length;
        for(const coordinate of ring){
          if(coordinate.length!==3)throw new Error('XYZ coordinate was not preserved');
          for(const value of coordinate){if(!Number.isFinite(value))throw new Error('Nonfinite coordinate');f64(value);negativeZeros+=Object.is(value,-0)?1:0;}
        }
      }
    }
  }
  flush();return{features:ordered.length,vertices,rings,polygons,negative_zeros:negativeZeros,canonical_sha256:hash.digest('hex')};
}
