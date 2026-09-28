import fs from 'node:fs';
import {openView,initTopoBuf} from './readers.mjs';
await initTopoBuf({module_or_path:fs.readFileSync(new URL('../../packages/topobuf-js/wasm/topobuf_wasm_bg.wasm',import.meta.url))});
const chunks=await openView('topobuf-none',fs.readFileSync(new URL('../../out/benchmark-building/topobuf-none.topobuf',import.meta.url)));
let arcs=0,refs=0,sharedArcs=0,storedVertices=0;
for(const chunk of chunks){
 const count=chunk.arcs.offsets.length-1;arcs+=count;
 storedVertices+=chunk.arcs.coordinates.length/chunk.dimensions;
 const uses=new Uint32Array(count);
 for(const layer of chunk.layers)for(const ref of layer.geometry.arcRefs){refs++;uses[ref>>>1]++;}
 sharedArcs+=uses.reduce((n,k)=>n+(k>1?1:0),0);
}
const result={chunks:chunks.length,arcs,arc_references:refs,shared_arcs:sharedArcs,stored_vertices:storedVertices,input_vertices:1534849};
fs.writeFileSync(new URL('../../out/benchmark-building/topology-stats.json',import.meta.url),JSON.stringify(result,null,2));
console.log(JSON.stringify(result));
