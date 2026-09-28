import fs from 'node:fs';
import { openView, materialize } from './readers.mjs';
const dir = new URL('../../out/benchmark-building/', import.meta.url);
const source=JSON.parse(fs.readFileSync(new URL('building.geojson',dir),'utf8')).features;
const topology=await openView('topojson',fs.readFileSync(new URL('building.topojson',dir)));
const target=materialize('topojson',topology);
const byId=new Map(target.map(f=>[f.properties.fid,f]));
const samePoint=(a,b)=>a.length===b.length&&a.every((v,d)=>Object.is(v,b[d]));
const sameRing=(a,b)=>a.length===b.length&&a.every((v,d)=>samePoint(v,b[d]));
function cyclic(a,b){
 if(a.length!==b.length)return false;
 const n=a.length-1;
 if(!samePoint(a[0],a[n])||!samePoint(b[0],b[n]))return false;
 for(let offset=0;offset<n;offset++)for(const step of [1,-1]){
  if(a.slice(0,n).every((p,i)=>samePoint(p,b[(offset+step*i+n*2)%n])))return true;
 }
 return false;
}
let changed=0,rotatedOnly=0,contentChanged=0,structureChanged=0,attributesChanged=0;
const examples=[]; const changedExamples=[]; let xyOnlyEquivalent=0;
for(const f of source){
 const t=byId.get(f.properties.fid);if(!t)throw new Error('Missing feature');
 if(f.properties.height!==t.properties.height)attributesChanged++;
 const a=f.geometry.coordinates.flat(), b=t.geometry.coordinates.flat();
 if(a.length!==b.length){changed++;structureChanged++;continue;}
 if(a.every((r,i)=>sameRing(r,b[i])))continue;
 changed++;
 if(a.every((r,i)=>cyclic(r,b[i])))rotatedOnly++;else { contentChanged++; if(a.every((r,i)=>cyclic(r.map(p=>p.slice(0,2)),b[i].map(p=>p.slice(0,2))))) xyOnlyEquivalent++; if(changedExamples.length<3) changedExamples.push({fid:f.properties.fid,source:a[0],restored:b[0]}); }
 if(examples.length<5)examples.push({fid:f.properties.fid,source:a[0],restored:b[0]});
}
const result={features:source.length,arcs:topology.arcs.length,changed,rotatedOnly,contentChanged,structureChanged,attributesChanged,xyOnlyEquivalent,examples,changedExamples};
fs.writeFileSync(new URL('topojson-diagnosis.json',dir),JSON.stringify(result,null,2));
console.log(JSON.stringify(result));
