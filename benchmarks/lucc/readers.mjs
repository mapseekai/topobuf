// All readers consume an already-buffered file. No rendering or network timing.
import * as topo from '../../out/benchmark-building/tools/node_modules/topojson-client/dist/topojson-client.js';
import { deserialize as fgbRaw } from '../../out/benchmark-building/tools/node_modules/flatgeobuf/lib/mjs/generic.js';
import { fromFeature } from '../../out/benchmark-building/tools/node_modules/flatgeobuf/lib/mjs/geojson/feature.js';
import { tableFromIPC } from '../../out/benchmark-building/tools/node_modules/apache-arrow/Arrow.dom.mjs';
import { TopoBufDataset, initTopoBuf, propertyAt, visitArc } from '../../packages/topobuf-js/dist/index.js';
export { initTopoBuf };
export async function openView(format, bytes) {
  if (format === 'geojson' || format === 'original') return JSON.parse(new TextDecoder().decode(bytes));
  if (format.startsWith('topojson')) return JSON.parse(new TextDecoder().decode(bytes));
  if (format.startsWith('flatgeobuf')) {
    const records = [];
    for await (const value of fgbRaw(bytes, { fromFeature: (id, feature, header) => ({id, feature, header}) })) records.push(value);
    return records;
  }
  if (format === 'geoarrow') return tableFromIPC(bytes);
  if (format.startsWith('topobuf')) {
    const dataset = await TopoBufDataset.open(bytes, {cacheBytes:0, source:{maxFullDownloadBytes:512*1024*1024}});
    const chunks = [];
    try { for await (const chunk of dataset.readChunks()) chunks.push(chunk); }
    finally { dataset.close(); }
    return chunks;
  }
  throw new Error('Unsupported benchmark format: ' + format);
}
function makeFeature(coordinates, properties) {
  return {type:'Feature', geometry:{type:'MultiPolygon', coordinates}, properties};
}
export function materialize(format, view) {
  if (format === 'geojson' || format === 'original') return view.features;
  if (format.startsWith('topojson')) return topo.feature(view, view.objects.lucc).features;
  if (format.startsWith('flatgeobuf')) return view.map(r => { const f=fromFeature(r.id,r.feature,r.header); f.properties=Object.assign(Object.fromEntries(r.header.columns.map(c=>[c.name,null])),f.properties); return f; });
  if (format === 'geoarrow') return arrowFeatures(view);
  const features = [];
  for (const chunk of view) for (const layer of chunk.layers) {
    if (layer.geometryType !== 6 || chunk.dimensions !== 2) throw new Error('Expected XY MultiPolygon');
    const g = layer.geometry;
    for (let i=0; i<layer.featureCount; i++) {
      const polygons=[];
      for (let p=g.offsets[i]; p<g.offsets[i+1]; p++) {
        const rings=[];
        for (let r=g.polygonOffsets[p]; r<g.polygonOffsets[p+1]; r++) {
          const ring=[];
          for (let a=g.ringOffsets[r]; a<g.ringOffsets[r+1]; a++) {
            visitArc(chunk,g.arcRefs[a],(coords,o)=>ring.push([coords[o],coords[o+1]]),a!==g.ringOffsets[r]);
          }
          rings.push(ring);
        }
        polygons.push(rings);
      }
      const properties={};
      for (const c of layer.columns) { const v=propertyAt(c,i,chunk.strings); properties[c.name]=typeof v==='bigint'?Number(v):v; }
      features.push(makeFeature(polygons,properties));
    }
  }
  return features;
}
function arrowFeatures(table) {
  const result=[];
  const geomIndex=table.schema.fields.findIndex(f=>f.metadata.get('ARROW:extension:name')==='geoarrow.multipolygon');
  if(geomIndex<0) throw new Error('GeoArrow native multipolygon extension missing');
  for(const batch of table.batches) {
    const g=batch.data.children[geomIndex];
    const p=g.children[0], r=p.children[0], coords=r.children[0];
    if(coords.children.length!==2) throw new Error('GeoArrow lost XY ordinates');
    if([g,p,r,coords].some(x=>x.offset!==0)) throw new Error('Unexpected sliced Arrow layout');
    const x=coords.children[0].values,y=coords.children[1].values;
    const attributes=table.schema.fields.filter((_,i)=>i!==geomIndex).map(f=>[f.name,batch.getChild(f.name)]);
    for(let i=0;i<batch.numRows;i++) {
      const polygons=[];
      for(let j=g.valueOffsets[i];j<g.valueOffsets[i+1];j++) {
        const rings=[];
        for(let k=p.valueOffsets[j];k<p.valueOffsets[j+1];k++) {
          const ring=[];
          for(let n=r.valueOffsets[k];n<r.valueOffsets[k+1];n++) ring.push([x[n],y[n]]);
          rings.push(ring);
        }
        polygons.push(rings);
      }
      result.push(makeFeature(polygons,Object.fromEntries(attributes.map(([k,v])=>[k,v.get(i)]))));
    }
  }
  return result;
}
