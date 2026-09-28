import crypto from 'node:crypto';
export function fingerprint(features) {
  const sorted=[...features].sort((a,b)=>a.properties.osm_id < b.properties.osm_id ? -1 : a.properties.osm_id > b.properties.osm_id ? 1 : 0);
  const hash=crypto.createHash('sha256'), buffer=Buffer.allocUnsafe(65536);
  let offset=0, vertices=0, rings=0, polygons=0, negativeZeros=0;
  const flush=()=>{ if(offset) { hash.update(buffer.subarray(0,offset));offset=0; } };
  const u32=n=>{ if(offset+4>buffer.length)flush();buffer.writeUInt32LE(n,offset);offset+=4; };
  const f64=n=>{ if(offset+8>buffer.length)flush();buffer.writeDoubleLE(n,offset);offset+=8; };
  u32(sorted.length);
  const seen=new Set();
  for(const feature of sorted) {
    if(feature.geometry.type!=='MultiPolygon') throw new Error('Geometry type changed');
    const id=feature.properties.osm_id;
    if(typeof id!=='string'||seen.has(id)) throw new Error('Missing/nonunique osm_id');
    seen.add(id);
    const props=Buffer.from(JSON.stringify(Object.fromEntries(Object.entries(feature.properties).sort(([a],[b])=>a<b?-1:a>b?1:0))));
    u32(props.length);flush();hash.update(props);
    const parts=feature.geometry.coordinates;u32(parts.length);polygons+=parts.length;
    for(const poly of parts) { u32(poly.length);rings+=poly.length;
      for(const ring of poly) { u32(ring.length);vertices+=ring.length;
        for(const p of ring) { if(p.length!==2)throw new Error('XY dimensions changed');
          for(const v of p) { if(!Number.isFinite(v))throw new Error('Nonfinite coordinate');f64(v);negativeZeros+=Object.is(v,-0)?1:0; }
        }
      }
    }
  }
  flush();return {features:sorted.length,vertices,rings,polygons,negative_zeros:negativeZeros,canonical_sha256:hash.digest('hex')};
}
