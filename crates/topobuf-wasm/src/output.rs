//! Copy validated column buffers into JS-owned memory. No pointers escape this call.
use crate::{error, js};
use js_sys::{
    Array, BigInt64Array, BigUint64Array, Float32Array, Float64Array, Int32Array, Object, Reflect,
    Uint32Array, Uint8Array,
};
use topobuf::proto;
use wasm_bindgen::prelude::*;

fn set(o: &Object, name: &str, value: impl Into<JsValue>) -> Result<(), JsValue> {
    Reflect::set(o, &JsValue::from_str(name), &value.into()).map(|_| ())
}
fn words(values: &[u64]) -> Float64Array {
    // BigUint64Array::from copies raw words. Reinterpreting that owned buffer
    // preserves -0 and every finite binary64 bit without integer-to-float casts.
    let words = BigUint64Array::from(values);
    Float64Array::new(&words.buffer())
}
fn property(c: &proto::PropertyColumn, strings: &[String]) -> Result<JsValue, JsValue> {
    let o = Object::new();
    set(&o, "name", strings[c.name as usize].as_str())?;
    set(&o, "type", c.r#type)?;
    set(&o, "validity", Uint8Array::from(c.validity.as_slice()))?;
    set(&o, "presence", Uint8Array::from(c.presence.as_slice()))?;
    let values: JsValue = match c.r#type {
        1 => Uint8Array::from(
            c.bool_values
                .iter()
                .map(|v| u8::from(*v))
                .collect::<Vec<_>>()
                .as_slice(),
        )
        .into(),
        2 => Int32Array::from(c.int32_values.as_slice()).into(),
        3 => Uint32Array::from(c.uint32_values.as_slice()).into(),
        4 => BigInt64Array::from(c.int64_values.as_slice()).into(),
        5 => BigUint64Array::from(c.uint64_values.as_slice()).into(),
        6 => Float32Array::from(c.float32_values.as_slice()).into(),
        7 => Float64Array::from(c.float64_values.as_slice()).into(),
        8 => Uint32Array::from(c.string_values.as_slice()).into(),
        9 => BigInt64Array::from(c.timestamp_millis_values.as_slice()).into(),
        _ => return Err(error("unsupported property type")),
    };
    set(&o, "values", values)?;
    Ok(o.into())
}
fn ids(c: &proto::IdColumn) -> Result<JsValue, JsValue> {
    let o = Object::new();
    set(&o, "type", c.r#type)?;
    set(&o, "validity", Uint8Array::from(c.validity.as_slice()))?;
    set(
        &o,
        "values",
        match c.r#type {
            0 => JsValue::NULL,
            1 => BigUint64Array::from(c.uint64_values.as_slice()).into(),
            2 => Uint32Array::from(c.string_values.as_slice()).into(),
            3 => BigInt64Array::from(c.int64_values.as_slice()).into(),
            _ => return Err(error("unsupported ID type")),
        },
    )?;
    Ok(o.into())
}
type GeometrySlices<'a> = (
    &'a [u32],
    &'a [u32],
    &'a [u32],
    &'a [u32],
    &'a [u32],
    &'a [u64],
);
fn geometry(g: &proto::layer::Geometry) -> Result<JsValue, JsValue> {
    use proto::layer::Geometry as G;
    let o = Object::new();
    let (offsets, parts, polygons, rings, refs, coords): GeometrySlices<'_> = match g {
        G::Points(g) => (&g.geometry_offsets, &[], &[], &[], &[], &g.coordinates),
        G::Multipoints(g) => (&g.geometry_offsets, &[], &[], &[], &[], &g.coordinates),
        G::Lines(g) => (&g.geometry_offsets, &[], &[], &[], &g.arc_refs, &[]),
        G::Multilines(g) => (
            &g.geometry_offsets,
            &g.part_offsets,
            &[],
            &[],
            &g.arc_refs,
            &[],
        ),
        G::Polygons(g) => (
            &g.geometry_offsets,
            &[],
            &[],
            &g.ring_offsets,
            &g.arc_refs,
            &[],
        ),
        G::Multipolygons(g) => (
            &g.geometry_offsets,
            &[],
            &g.polygon_offsets,
            &g.ring_offsets,
            &g.arc_refs,
            &[],
        ),
    };
    for (key, value) in [
        ("offsets", offsets),
        ("partOffsets", parts),
        ("polygonOffsets", polygons),
        ("ringOffsets", rings),
        ("arcRefs", refs),
    ] {
        set(&o, key, Uint32Array::from(value))?;
    }
    set(&o, "coordinates", words(coords))?;
    Ok(o.into())
}
pub fn chunk(c: &proto::Chunk, m: &proto::DatasetMetadata) -> Result<JsValue, JsValue> {
    let o = Object::new();
    set(&o, "id", c.id)?;
    set(&o, "dimensions", m.dimensions)?;
    set(&o, "bbox", js(&c.bbox)?)?;
    let strings = &c
        .strings
        .as_ref()
        .ok_or_else(|| error("missing dictionary"))?
        .values;
    set(&o, "strings", js(strings)?)?;
    let a = c.arcs.as_ref().ok_or_else(|| error("missing arcs"))?;
    let arcs = Object::new();
    set(&arcs, "offsets", Uint32Array::from(a.offsets.as_slice()))?;
    set(&arcs, "coordinates", words(&a.coordinates))?;
    set(&o, "arcs", arcs)?;
    let layers = Array::new();
    for l in &c.layers {
        let v = Object::new();
        set(&v, "id", l.layer_id)?;
        set(&v, "name", strings[l.name as usize].as_str())?;
        set(&v, "geometryType", l.geometry_type)?;
        set(&v, "featureCount", l.feature_count)?;
        set(&v, "rowStart", js(&l.row_start)?)?;
        set(&v, "bbox", js(&l.bbox)?)?;
        set(
            &v,
            "validity",
            Uint8Array::from(l.geometry_validity.as_slice()),
        )?;
        set(
            &v,
            "ids",
            ids(l.ids.as_ref().ok_or_else(|| error("missing IDs"))?)?,
        )?;
        set(
            &v,
            "geometry",
            geometry(
                l.geometry
                    .as_ref()
                    .ok_or_else(|| error("missing geometry"))?,
            )?,
        )?;
        let cols = Array::new();
        for p in &l.properties {
            cols.push(&property(p, strings)?);
        }
        set(&v, "columns", cols)?;
        layers.push(&v);
    }
    set(&o, "layers", layers)?;
    Ok(o.into())
}
