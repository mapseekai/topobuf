import fs from 'node:fs';
import {openView,materialize} from './readers.mjs';
const dir=new URL('../../out/benchmark-lucc/',import.meta.url);
const src=JSON.parse(fs.readFileSync(new URL('lucc.geojson',dir))).features;
const v=await openView('topojson',fs.readFileSync(new URL('lucc.topojson',dir)));
const dst=new Map(materialize('topojson',v).map(f=>[f.properties.osm_id,f]));
const eq=(a,b)=>a.length===b.length&&a.every((x,i)=>Object.is(x,b[i]));
const exact=(a,b)=>a.length===b.length&&a.every((x,i)=>eq(x,b[i]));
function cyclic(a,b){
 if(a.length!==b.length)return false;const n=a.length-1;
 if(!eq(a[0],a[n])||!eq(b[0],b[n]))return false;
 for(let j=0;j<n;j++)if(eq(a[0],b[j]))for(const step of [1,-1]){
  let valid=true;for(let i=0;i<n;i++)if(!eq(a[i],b[(j+step*i+n*2)%n])){valid=false;break;}
  if(valid)return true;
 }
 return false;
}
const result={features:src.length,arcs:v.arcs.length,changed:0,rotatedOnly:0,contentChanged:0,structureChanged:0,attributesChanged:0};
const props=x=>JSON.stringify(Object.fromEntries(Object.entries(x).sort(([a],[b])=>a<b?-1:a>b?1:0)));
for(const f of src){const t=dst.get(f.properties.osm_id);if(!t)throw Error('Missing feature');
 if(props(f.properties)!==props(t.properties))result.attributesChanged++;
 const a=f.geometry.coordinates.flat(),b=t.geometry.coordinates.flat();
 if(a.length!==b.length){result.structureChanged++;result.changed++;continue;}
 if(a.every((r,i)=>exact(r,b[i])))continue;result.changed++;
 if(a.every((r,i)=>cyclic(r,b[i])))result.rotatedOnly++;else result.contentChanged++;
}
fs.writeFileSync(new URL('topojson-diagnosis.json',dir),JSON.stringify(result,null,2));
console.log(result);
