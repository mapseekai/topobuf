import {openView,materialize,initTopoBuf} from './readers.mjs';
window.runBenchmark=async(format,url,repeats=7)=>{
  await initTopoBuf({module_or_path:new URL('/topobuf.wasm',location.href)});
  const bytes=new Uint8Array(await(await fetch(url)).arrayBuffer());
  const timings=[];let view,features;
  for(let i=0;i<repeats+2;i++){
    view=undefined;features=undefined;window.gc?.();
    const start=performance.now();view=await openView(format,bytes);const decoded=performance.now();
    features=materialize(format,view);const full=performance.now();
    if(features.length!==251014)throw new Error('Feature count mismatch');
    if(i>=2)timings.push({view_ms:decoded-start,full_ready_ms:full-start});
  }
  let vertices=0,polygons=0,rings=0;
  for(const feature of features)for(const polygon of feature.geometry.coordinates){
    polygons++;rings+=polygon.length;
    for(const ring of polygon){vertices+=ring.length;if(ring.some(p=>p.length!==3))throw new Error('XYZ loss');}
  }
  const stats=values=>{const a=[...values].sort((a,b)=>a-b);return{median:a[Math.floor(a.length/2)],min:a[0],max:a.at(-1)};};
  return{format,bytes:bytes.byteLength,features:features.length,vertices,polygons,rings,repeats,warmups:2,
    view_ms:stats(timings.map(t=>t.view_ms)),full_ready_ms:stats(timings.map(t=>t.full_ready_ms)),timings};
};
window.ready=true;
