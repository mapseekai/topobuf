import fs from 'node:fs';
import {openView} from './readers.mjs';
import {calcTreeSize} from '../../out/benchmark-building/tools/node_modules/flatgeobuf/lib/mjs/packedrtree.js';
const dir=new URL('../../out/benchmark-lucc/',import.meta.url);
const results=[];const size=v=>Buffer.byteLength(JSON.stringify(v));
for(const [format,file] of [['geojson','lucc.geojson'],['topojson','lucc.topojson'],['topojson-exact','topojson-exact.topojson']]){
 const v=JSON.parse(fs.readFileSync(new URL(file,dir)));const bytes=fs.statSync(new URL(file,dir)).size;
 let coordinates=0,properties=0,references=0;
 if(format==='geojson')for(const f of v.features){coordinates+=size(f.geometry.coordinates);properties+=size(f.properties);}
 else {coordinates=size(v.arcs);for(const obj of Object.values(v.objects))for(const f of obj.geometries){properties+=size(f.properties);references+=size(f.arcs);}}
 results.push({format,bytes,parts:{coordinates_json:coordinates,properties_json:properties,references_json:references,other_json:bytes-coordinates-properties-references}});
 global.gc?.();
}
for(const format of ['flatgeobuf','flatgeobuf-noindex']){
 const bytes=fs.readFileSync(new URL(format+'.fgb',dir));const records=await openView(format,bytes);
 const header=records[0].header;const index=header.indexNodeSize>0?calcTreeSize(header.featuresCount,header.indexNodeSize):0;
 let coords=0,offsets=0,props=0;
 function geometry(g){coords+=8*(g.xyLength()+g.zLength()+g.mLength()+g.tLength()+g.tmLength());offsets+=4*g.endsLength();for(let i=0;i<g.partsLength();i++)geometry(g.parts(i));}
 for(const r of records){geometry(r.feature.geometry());props+=r.feature.propertiesLength();}
 const metadata=12+bytes.readUInt32LE(8);
 results.push({format,bytes:bytes.length,parts:{coordinate_values:coords,geometry_offsets:offsets,property_blob:props,header:metadata,spatial_index:index,flatbuffer_structure:bytes.length-coords-offsets-props-metadata-index}});
 global.gc?.();
}
{
 const bytes=fs.readFileSync(new URL('geoarrow.arrow',dir));const table=await openView('geoarrow',bytes);
 const index=table.schema.fields.findIndex(f=>f.metadata.get('ARROW:extension:name')==='geoarrow.multipolygon');
 const parts={coordinate_values:0,geometry_offsets:0,geometry_validity:0,property_values:0,property_offsets:0,property_validity:0};
 function count(d,geometry){
  if(d.offset!==0)throw Error('Sliced Arrow buffer is not part of this accounting profile');
  const offsets=d.valueOffsets;
  if(offsets?.length)parts[geometry?'geometry_offsets':'property_offsets']+=(d.length+1)*offsets.BYTES_PER_ELEMENT;
  if(d.nullCount>0)parts[geometry?'geometry_validity':'property_validity']+=Math.ceil(d.length/8);
  if(d.values?.length){
   const n=offsets?.length?Number(offsets[d.length]-offsets[0]):d.length*d.values.BYTES_PER_ELEMENT;
   parts[geometry?'coordinate_values':'property_values']+=n;
  }
  for(const child of d.children)count(child,geometry);
 }
 for(const batch of table.batches)batch.data.children.forEach((d,i)=>count(d,i===index));
 parts.ipc_metadata_and_padding=bytes.length-Object.values(parts).reduce((a,b)=>a+b,0);
 if(parts.ipc_metadata_and_padding<0)throw Error('Arrow payload accounting overflow');
 results.push({format:'geoarrow',bytes:bytes.length,parts});
}
for(const result of results){
 if(Object.values(result.parts).some(v=>v<0)||Object.values(result.parts).reduce((a,b)=>a+b,0)!==result.bytes)throw Error('Byte sum mismatch');
}
fs.writeFileSync(new URL('other-parts.json',dir),JSON.stringify(results,null,2));
console.log(JSON.stringify(results,null,2));
