//! TopoJSON interchange. Its transform/deltas apply to X/Y only; Z stays absolute.
use crate::{
    EncodeOptions, Result,
    codec::{self, ChunkInput},
    columns, coordinates,
    error::{ResultExt, bail, ensure},
    geojson,
    model::{
        Coord, Dataset, Dimensions, Feature, FeatureId, Geometry, GeometryKind, Layer, Limits,
    },
    proto,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

struct Importer<'a> {
    arcs: Vec<Vec<Coord>>,
    transform: Option<([f64; 2], [f64; 2])>,
    dimensions: Option<Dimensions>,
    expanded: usize,
    limits: &'a Limits,
}
impl Importer<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.expanded = self
            .expanded
            .checked_add(n)
            .context("TopoJSON expansion overflow")?;
        ensure!(
            self.expanded <= self.limits.max_expanded_coordinates,
            "TopoJSON expanded coordinate limit exceeded"
        );
        Ok(())
    }
    fn point(&mut self, v: &Value) -> Result<Coord> {
        self.charge(1)?;
        let mut p = geojson::position(v, &mut self.dimensions)?;
        if let Some((s, t)) = self.transform {
            for d in 0..2 {
                ensure!(
                    p[d].fract() == 0.0 && p[d] >= i32::MIN as f64 && p[d] <= i32::MAX as f64,
                    "transformed TopoJSON coordinates must be int32"
                );
                p[d] = p[d] * s[d] + t[d];
                ensure!(p[d].is_finite(), "TopoJSON transform overflow");
            }
        }
        Ok(p)
    }
    fn path(&mut self, v: &Value) -> Result<Vec<Coord>> {
        let mut out = Vec::new();
        for (i, r) in v
            .as_array()
            .context("TopoJSON arc references must be an array")?
            .iter()
            .enumerate()
        {
            let r = r
                .as_i64()
                .context("TopoJSON arc index must be an integer")?;
            ensure!(
                (i32::MIN as i64..=i32::MAX as i64).contains(&r),
                "TopoJSON arc index exceeds int32"
            );
            let id = if r < 0 { -r - 1 } else { r } as usize;
            let arc = self
                .arcs
                .get(id)
                .context("TopoJSON arc reference out of range")?;
            ensure!(arc.len() >= 2, "TopoJSON arc is too short");
            let n = arc.len() - usize::from(i != 0);
            if i != 0 {
                ensure!(
                    out.last() == if r < 0 { arc.last() } else { arc.first() },
                    "disconnected TopoJSON arcs"
                );
            }
            self.charge(n)?;
            let arc = &self.arcs[id];
            out.try_reserve_exact(n)?;
            for j in usize::from(i != 0)..arc.len() {
                out.push(arc[if r < 0 { arc.len() - 1 - j } else { j }]);
            }
        }
        Ok(out)
    }
    fn parts(&mut self, v: &Value) -> Result<Vec<Vec<Coord>>> {
        v.as_array()
            .context("TopoJSON arcs must be arrays")?
            .iter()
            .map(|p| self.path(p))
            .collect()
    }
    fn geometry(&mut self, v: &Value) -> Result<Option<Geometry>> {
        if v.get("type").is_some_and(Value::is_null) {
            return Ok(None);
        }
        let kind = v
            .get("type")
            .and_then(Value::as_str)
            .context("TopoJSON geometry type is required")?;
        let coordinates = v.get("coordinates").unwrap_or(&Value::Null);
        let arcs = v.get("arcs").unwrap_or(&Value::Null);
        Ok(Some(match kind {
            "Point" => {
                if coordinates.as_array().is_some_and(Vec::is_empty) {
                    Geometry::Point(None)
                } else {
                    Geometry::Point(Some(self.point(coordinates)?))
                }
            }
            "MultiPoint" => Geometry::MultiPoint(
                coordinates
                    .as_array()
                    .context("coordinates array is required")?
                    .iter()
                    .map(|v| self.point(v))
                    .collect::<Result<_>>()?,
            ),
            "LineString" => Geometry::LineString(self.path(arcs)?),
            "MultiLineString" => Geometry::MultiLineString(self.parts(arcs)?),
            "Polygon" => Geometry::Polygon(self.parts(arcs)?),
            "MultiPolygon" => Geometry::MultiPolygon(
                arcs.as_array()
                    .context("arcs array is required")?
                    .iter()
                    .map(|v| self.parts(v))
                    .collect::<Result<_>>()?,
            ),
            "GeometryCollection" => {
                bail!("nested TopoJSON GeometryCollection must be split explicitly")
            }
            _ => bail!("unsupported TopoJSON geometry type {kind}"),
        }))
    }
}

/// Parses a TopoJSON `Topology` byte slice into a validated [`Dataset`].
///
/// # Errors
///
/// Returns an error if input exceeds `limits`, is invalid TopoJSON, or violates CRS/arc rules.
pub fn from_slice(bytes: &[u8], srid_hint: Option<u32>, limits: &Limits) -> Result<Dataset> {
    ensure!(
        bytes.len() <= limits.max_input_bytes,
        "TopoJSON input size limit exceeded"
    );
    let root: Value = serde_json::from_slice(bytes)?;
    ensure!(
        root.get("type").and_then(Value::as_str) == Some("Topology"),
        "expected TopoJSON Topology"
    );
    let transform = if let Some(t) = root.get("transform") {
        let s = t
            .get("scale")
            .and_then(Value::as_array)
            .context("missing TopoJSON scale")?;
        let tr = t
            .get("translate")
            .and_then(Value::as_array)
            .context("missing TopoJSON translate")?;
        ensure!(
            s.len() == 2 && tr.len() == 2,
            "TopoJSON transform must have exactly two dimensions"
        );
        let mut scale = [0.0; 2];
        let mut translate = [0.0; 2];
        for d in 0..2 {
            scale[d] = s[d].as_f64().context("invalid scale")?;
            translate[d] = tr[d].as_f64().context("invalid translate")?;
            ensure!(
                scale[d].is_finite() && scale[d] != 0.0 && translate[d].is_finite(),
                "invalid TopoJSON transform"
            );
        }
        Some((scale, translate))
    } else {
        None
    };
    let mut importer = Importer {
        arcs: vec![],
        transform,
        dimensions: root
            .get("topobuf:dimensions")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?,
        expanded: 0,
        limits,
    };
    let arcs = root
        .get("arcs")
        .and_then(Value::as_array)
        .context("TopoJSON arcs array is required")?;
    ensure!(
        arcs.len() <= limits.max_arcs,
        "TopoJSON arc count limit exceeded"
    );
    let mut stored = 0usize;
    for arc in arcs {
        let positions = arc.as_array().context("arc must be an array")?;
        stored = stored
            .checked_add(positions.len())
            .context("TopoJSON coordinate count overflow")?;
        ensure!(
            stored <= limits.max_coordinates,
            "TopoJSON stored coordinate limit exceeded"
        );
        let mut decoded = Vec::new();
        let mut current = [0i64; 2];
        for position in positions {
            let mut p = geojson::position(position, &mut importer.dimensions)?;
            if let Some((s, t)) = transform {
                for d in 0..2 {
                    ensure!(
                        p[d].fract() == 0.0 && p[d] >= i32::MIN as f64 && p[d] <= i32::MAX as f64,
                        "TopoJSON delta must be int32"
                    );
                    current[d] = current[d]
                        .checked_add(p[d] as i64)
                        .context("TopoJSON delta overflow")?;
                    ensure!(
                        (i32::MIN as i64..=i32::MAX as i64).contains(&current[d]),
                        "TopoJSON coordinate accumulation exceeds int32"
                    );
                    p[d] = current[d] as f64 * s[d] + t[d];
                    ensure!(p[d].is_finite(), "TopoJSON coordinate overflow");
                }
            }
            decoded.push(p);
        }
        ensure!(
            decoded.len() >= 2,
            "TopoJSON arcs require two or more positions"
        );
        importer.arcs.push(decoded);
    }
    let objects = root
        .get("objects")
        .and_then(Value::as_object)
        .context("TopoJSON objects are required")?;
    let mut records = Vec::new();
    let mut empty_layers = Vec::new();
    for (name, obj) in objects {
        let members: Vec<&Value> =
            if obj.get("type").and_then(Value::as_str) == Some("GeometryCollection") {
                ensure!(
                    obj.get("id").is_none() && obj.get("properties").is_none(),
                    "collection-level IDs/properties require explicit application mapping"
                );
                obj.get("geometries")
                    .and_then(Value::as_array)
                    .context("collection geometries are required")?
                    .iter()
                    .collect()
            } else {
                vec![obj]
            };
        if members.is_empty() {
            let kind = match obj.get("topobuf:geometryType").and_then(Value::as_i64) {
                None => GeometryKind::Point,
                Some(raw) => GeometryKind::try_from(i32::try_from(raw)?)?,
            };
            empty_layers.push((name.clone(), kind));
        }
        for obj in members {
            ensure!(
                records.len() < limits.max_features,
                "TopoJSON feature limit exceeded"
            );
            let geometry = importer.geometry(obj)?;
            let kind = match &geometry {
                Some(g) => Some(g.kind()),
                None => match obj.get("topobuf:geometryType").and_then(Value::as_i64) {
                    None | Some(0) => None,
                    Some(raw) => Some(GeometryKind::try_from(i32::try_from(raw)?)?),
                },
            };
            let properties = match obj.get("properties") {
                None | Some(Value::Null) => BTreeMap::new(),
                Some(Value::Object(p)) => p.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                _ => bail!("TopoJSON properties must be an object"),
            };
            let id = FeatureId::from_json(obj.get("id").unwrap_or(&Value::Null))?;
            records.push((
                name.clone(),
                kind,
                Feature {
                    id,
                    geometry,
                    properties,
                },
            ));
        }
    }
    let embedded = root
        .get("topobuf:srid")
        .filter(|v| !v.is_null())
        .map(|v| Ok::<u32, crate::Error>(v.as_u64().context("invalid embedded SRID")?.try_into()?))
        .transpose()?;
    if let (Some(a), Some(b)) = (srid_hint, embedded) {
        ensure!(a == b, "SRID hint conflicts with TopoJSON metadata");
    }
    let mut ds = geojson::dataset_from_records(
        records,
        importer.dimensions.unwrap_or(Dimensions::Xy),
        srid_hint.or(embedded),
        limits,
    )?;
    for (name, kind) in empty_layers {
        ds.layers.push(Layer {
            name,
            geometry_type: kind,
            features: vec![],
        });
    }
    ds.wkt = root
        .get("topobuf:wkt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    geojson::read_context(&root, &mut ds, limits)?;
    ds.validate(limits)?;
    ds.resolve_schemas(limits)?;
    Ok(ds)
}

fn range(offsets: &[u32], i: usize) -> std::ops::Range<usize> {
    offsets[i] as usize..offsets[i + 1] as usize
}
fn arc_refs(refs: &[u32]) -> Value {
    json!(
        refs.iter()
            .map(|r| {
                let id = i64::from(*r >> 1);
                if *r & 1 == 0 { id } else { -1 - id }
            })
            .collect::<Vec<_>>()
    )
}
fn point(coords: &[u64], i: usize, m: &proto::DatasetMetadata) -> Value {
    let d = m.dimensions as usize;
    json!(
        coords[i * d..(i + 1) * d]
            .iter()
            .copied()
            .map(f64::from_bits)
            .collect::<Vec<_>>()
    )
}

/// Converts a [`Dataset`] into a TopoJSON `Topology` value with shared arcs.
///
/// # Errors
///
/// Returns an error if validation, chunk encoding, or JSON serialization fails.
pub fn to_value(ds: &Dataset, options: &EncodeOptions) -> Result<Value> {
    let metadata = codec::metadata(ds, options)?;
    let dimensions = Dimensions::try_from(metadata.dimensions)?;
    let inputs: Vec<_> = ds
        .layers
        .iter()
        .enumerate()
        .map(|(id, l)| ChunkInput {
            layer_id: id as u32,
            row_start: 0,
            features: &l.features,
        })
        .collect();
    let chunk = codec::encode_chunk(0, &inputs, &metadata, &options.limits)?;
    let table = chunk.arcs.as_ref().context("missing encoded arc table")?;
    let strings = chunk
        .strings
        .as_ref()
        .context("missing encoded string table")?;
    let mut arcs = Vec::new();
    for id in 0..table.offsets.len() - 1 {
        let coords = coordinates::decoded_arc(table, id, dimensions)?;
        let arc = coords
            .iter()
            .map(|p| {
                json!(
                    p[..dimensions.as_usize()]
                        .iter()
                        .copied()
                        .map(f64::from_bits)
                        .collect::<Vec<_>>()
                )
            })
            .collect();
        arcs.push(Value::Array(arc));
    }
    let mut objects = Map::new();
    for layer in &chunk.layers {
        let schema = &metadata.layers[layer.layer_id as usize];
        let n = layer.feature_count as usize;
        let ids_col = layer.ids.as_ref().context("missing encoded ID column")?;
        let ids = columns::decode_ids(ids_col, schema.id_type, n, strings)?;
        let properties = columns::decode_properties(&layer.properties, schema, strings, n)?;
        let mut geometries = Vec::new();
        for i in 0..n {
            let mut obj = Map::new();
            if !columns::bit(&layer.geometry_validity, i) {
                obj.insert("type".into(), Value::Null);
                obj.insert("topobuf:geometryType".into(), json!(layer.geometry_type));
            } else {
                let kind = GeometryKind::try_from(layer.geometry_type)?;
                obj.insert("type".into(), json!(kind.as_str()));
                use proto::layer::Geometry as G;
                let layer_geom = layer
                    .geometry
                    .as_ref()
                    .context("missing encoded layer geometry")?;
                let (key, value) = match layer_geom {
                    G::Points(g) => (
                        "coordinates",
                        if g.geometry_offsets[i] == g.geometry_offsets[i + 1] {
                            json!([])
                        } else {
                            point(&g.coordinates, g.geometry_offsets[i] as usize, &metadata)
                        },
                    ),
                    G::Multipoints(g) => (
                        "coordinates",
                        Value::Array(
                            range(&g.geometry_offsets, i)
                                .map(|j| point(&g.coordinates, j, &metadata))
                                .collect(),
                        ),
                    ),
                    G::Lines(g) => ("arcs", arc_refs(&g.arc_refs[range(&g.geometry_offsets, i)])),
                    G::Multilines(g) => (
                        "arcs",
                        Value::Array(
                            range(&g.geometry_offsets, i)
                                .map(|j| arc_refs(&g.arc_refs[range(&g.part_offsets, j)]))
                                .collect(),
                        ),
                    ),
                    G::Polygons(g) => (
                        "arcs",
                        Value::Array(
                            range(&g.geometry_offsets, i)
                                .map(|j| arc_refs(&g.arc_refs[range(&g.ring_offsets, j)]))
                                .collect(),
                        ),
                    ),
                    G::Multipolygons(g) => (
                        "arcs",
                        Value::Array(
                            range(&g.geometry_offsets, i)
                                .map(|j| {
                                    Value::Array(
                                        range(&g.polygon_offsets, j)
                                            .map(|k| {
                                                arc_refs(&g.arc_refs[range(&g.ring_offsets, k)])
                                            })
                                            .collect(),
                                    )
                                })
                                .collect(),
                        ),
                    ),
                };
                obj.insert(key.into(), value);
            }
            if let Some(id) = &ids[i] {
                obj.insert("id".into(), serde_json::to_value(id)?);
            }
            obj.insert("properties".into(), serde_json::to_value(&properties[i])?);
            geometries.push(Value::Object(obj));
        }
        objects.insert(schema.name.clone(),json!({"type":"GeometryCollection","geometries":geometries,"topobuf:geometryType":schema.geometry_type}));
    }
    let mut root = json!({"type":"Topology","arcs":arcs,"objects":objects});
    if let Some(srid) = ds.srid {
        root["topobuf:srid"] = json!(srid);
    }
    if !ds.wkt.is_empty() {
        root["topobuf:wkt"] = json!(ds.wkt);
    }
    geojson::write_context(&mut root, ds)?;
    Ok(root)
}
