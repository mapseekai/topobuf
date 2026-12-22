//! GeoJSON import/export and shared `TopoBufContext` v1 JSON metadata helpers.

use crate::{
    LayerDefinition, Result, SpatialReference,
    error::{ResultExt, bail, ensure},
    model::{
        Coord, Dataset, Dimensions, Feature, FeatureId, Geometry, GeometryKind, Layer, Limits,
    },
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Coordinate reference output policy for [`to_value`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrsOutput {
    /// Strict RFC 7946 export; rejects datasets that are not `EPSG:4326`.
    Rfc7946,
    /// Emit GeoJSON-shaped coordinates in the dataset's native CRS without reprojection.
    Native,
}

pub(crate) fn position(v: &Value, dimensions: &mut Option<Dimensions>) -> Result<Coord> {
    let a = v.as_array().context("position must be an array")?;
    let dim = Dimensions::try_from(u32::try_from(a.len()).context("invalid position length")?)
        .map_err(|source| source.wrap("positions must be XY or XYZ; M/ZM is not inferred"))?;
    if let Some(d) = dimensions {
        ensure!(*d == dim, "mixed coordinate dimensions");
    }
    *dimensions = Some(dim);
    let mut p = [0.0; 3];
    for (i, v) in a.iter().enumerate() {
        p[i] = v.as_f64().context("coordinate must be numeric")?;
        ensure!(p[i].is_finite(), "coordinate must be finite");
    }
    Ok(p)
}

fn positions(
    v: &Value,
    d: &mut Option<Dimensions>,
    count: &mut usize,
    limits: &Limits,
) -> Result<Vec<Coord>> {
    let a = v.as_array().context("coordinates must be an array")?;
    *count = count
        .checked_add(a.len())
        .context("coordinate count overflow")?;
    ensure!(
        *count <= limits.max_coordinates,
        "GeoJSON coordinate limit exceeded"
    );
    a.iter().map(|p| position(p, d)).collect()
}

fn parts(
    v: &Value,
    d: &mut Option<Dimensions>,
    count: &mut usize,
    limits: &Limits,
) -> Result<Vec<Vec<Coord>>> {
    v.as_array()
        .context("coordinates must be an array")?
        .iter()
        .map(|p| positions(p, d, count, limits))
        .collect()
}

pub(crate) fn geometry(
    v: &Value,
    d: &mut Option<Dimensions>,
    count: &mut usize,
    limits: &Limits,
) -> Result<Option<Geometry>> {
    if v.is_null() {
        return Ok(None);
    }
    let kind = v
        .get("type")
        .and_then(Value::as_str)
        .context("geometry type is required")?;
    let c = v.get("coordinates").unwrap_or(&Value::Null);
    Ok(Some(match kind {
        "Point" => {
            if c.as_array().is_some_and(Vec::is_empty) {
                Geometry::Point(None)
            } else {
                *count += 1;
                ensure!(
                    *count <= limits.max_coordinates,
                    "coordinate limit exceeded"
                );
                Geometry::Point(Some(position(c, d)?))
            }
        }
        "MultiPoint" => Geometry::MultiPoint(positions(c, d, count, limits)?),
        "LineString" => Geometry::LineString(positions(c, d, count, limits)?),
        "MultiLineString" => Geometry::MultiLineString(parts(c, d, count, limits)?),
        "Polygon" => Geometry::Polygon(parts(c, d, count, limits)?),
        "MultiPolygon" => Geometry::MultiPolygon(
            c.as_array()
                .context("coordinates must be an array")?
                .iter()
                .map(|p| parts(p, d, count, limits))
                .collect::<Result<_>>()?,
        ),
        "GeometryCollection" => bail!(
            "GeoJSON GeometryCollection must be split explicitly; feature identity is not discarded"
        ),
        _ => bail!("unsupported GeoJSON geometry type {kind}"),
    }))
}

/// Parses a GeoJSON byte slice into a validated [`Dataset`].
///
/// # Errors
///
/// Returns an error if input exceeds `limits`, is invalid JSON/GeoJSON, or violates CRS rules.
pub fn from_slice(
    bytes: &[u8],
    layer_name: &str,
    srid: Option<u32>,
    limits: &Limits,
) -> Result<Dataset> {
    ensure!(
        bytes.len() <= limits.max_input_bytes,
        "JSON input limit exceeded; use NDJSON/streaming input for large datasets"
    );
    from_value(&serde_json::from_slice(bytes)?, layer_name, srid, limits)
}

/// Converts a parsed GeoJSON [`Value`] into a validated [`Dataset`].
///
/// # Errors
///
/// Returns an error if the JSON contains unsupported geometry types, conflicting CRS metadata,
/// mixed dimensions, or exceeds `limits`.
pub fn from_value(
    root: &Value,
    layer_name: &str,
    srid: Option<u32>,
    limits: &Limits,
) -> Result<Dataset> {
    ensure!(
        root.get("crs").is_none(),
        "legacy GeoJSON crs requires explicit conversion"
    );
    let embedded = root
        .get("topobuf:srid")
        .filter(|v| !v.is_null())
        .map(|v| Ok::<u32, crate::Error>(v.as_u64().context("invalid topobuf:srid")?.try_into()?))
        .transpose()?;
    if let (Some(a), Some(b)) = (srid, embedded) {
        ensure!(a == b, "SRID hint conflicts with embedded SRID");
    }
    let wkt = root
        .get("topobuf:wkt")
        .map(|v| v.as_str().context("topobuf:wkt must be a string"))
        .transpose()?
        .unwrap_or("");
    let effective_srid = srid.or(embedded).or_else(|| {
        (root.get("topobuf:srid").is_none()
            && root.get("topobuf:reference").is_none()
            && wkt.is_empty())
        .then_some(4326)
    });
    ensure!(
        wkt.is_empty() || effective_srid.is_none(),
        "use either EPSG or WKT, not both"
    );
    let mut dimensions = root
        .get("topobuf:dimensions")
        .map(|v| {
            let raw: u32 = v.as_u64().context("invalid dimensions")?.try_into()?;
            Dimensions::try_from(raw)
        })
        .transpose()?;
    let mut count = 0;
    let mut records = Vec::new();
    let root_type = root
        .get("type")
        .and_then(Value::as_str)
        .context("GeoJSON type is required")?;
    let features: Vec<&Value> = match root_type {
        "FeatureCollection" => root
            .get("features")
            .and_then(Value::as_array)
            .context("features array is required")?
            .iter()
            .collect(),
        "Feature" => vec![root],
        _ => {
            let g = geometry(root, &mut dimensions, &mut count, limits)?
                .context("root geometry cannot be null")?;
            records.push((layer_name.to_string(), Some(g.kind()), Feature::new(g)));
            vec![]
        }
    };
    ensure!(
        features.len() <= limits.max_features,
        "GeoJSON feature limit exceeded"
    );
    for feature in features {
        ensure!(
            feature.get("type").and_then(Value::as_str) == Some("Feature"),
            "collection member is not a Feature"
        );
        let g = geometry(
            feature
                .get("geometry")
                .context("Feature geometry is required")?,
            &mut dimensions,
            &mut count,
            limits,
        )?;
        let name = feature
            .get("topobuf:layer")
            .and_then(Value::as_str)
            .unwrap_or(layer_name)
            .to_owned();
        let kind = match &g {
            Some(g) => Some(g.kind()),
            None => match feature.get("topobuf:geometryType").and_then(Value::as_i64) {
                None | Some(0) => None,
                Some(raw) => Some(GeometryKind::try_from(i32::try_from(raw)?)?),
            },
        };
        let properties = match feature.get("properties") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(p)) => p.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            _ => bail!("properties must be an object or null"),
        };
        let id = FeatureId::from_json(feature.get("id").unwrap_or(&Value::Null))?;
        records.push((
            name,
            kind,
            Feature {
                geometry: g,
                properties,
                id,
            },
        ));
    }
    let mut ds = dataset_from_records(
        records,
        dimensions.unwrap_or(Dimensions::Xy),
        effective_srid,
        limits,
    )?;
    ds.wkt = wkt.to_owned();
    ds.name = root
        .get("topobuf:name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    read_context(root, &mut ds, limits)?;
    ds.validate(limits)?;
    ds.resolve_schemas(limits)?;
    Ok(ds)
}

pub(crate) fn dataset_from_records(
    mut records: Vec<(String, Option<GeometryKind>, Feature)>,
    dimensions: Dimensions,
    srid: Option<u32>,
    limits: &Limits,
) -> Result<Dataset> {
    let mut kinds: BTreeMap<String, BTreeSet<GeometryKind>> = BTreeMap::new();
    for (name, kind, _) in &records {
        if let Some(kind) = kind {
            kinds.entry(name.clone()).or_default().insert(*kind);
        }
    }
    for (name, kind, _) in &mut records {
        if kind.is_none() {
            let candidates = kinds
                .get(name)
                .context("NULL geometry requires an explicit geometry type")?;
            ensure!(
                candidates.len() == 1,
                "NULL geometry has ambiguous layer type; supply topobuf:geometryType"
            );
            *kind = candidates.first().copied();
        }
        if let Some(k) = kind {
            kinds.entry(name.clone()).or_default().insert(*k);
        }
    }
    let mut ds = Dataset {
        dimensions,
        srid,
        ..Dataset::default()
    };
    let mut indexes = BTreeMap::new();
    for (base, kind, feature) in records {
        let kind = kind.context("missing geometry type")?;
        let name = if kinds[&base].len() > 1 {
            format!("{base}/{}", kind.as_str())
        } else {
            base.clone()
        };
        let key = (base, kind);
        let index = if let Some(i) = indexes.get(&key) {
            *i
        } else {
            ensure!(
                !ds.layers.iter().any(|l| l.name == name),
                "layer name collision after geometry-type partitioning"
            );
            let i = ds.layers.len();
            ds.layers.push(Layer {
                name,
                geometry_type: kind,
                features: vec![],
            });
            indexes.insert(key, i);
            i
        };
        ds.layers[index].features.push(feature);
    }
    ds.validate(limits)?;
    Ok(ds)
}

pub(crate) fn coord_value(p: &Coord, dimensions: Dimensions) -> Value {
    json!(&p[..dimensions.as_usize()])
}

/// Converts a single [`Geometry`] into its GeoJSON JSON object representation.
#[must_use]
pub fn geometry_value(g: &Geometry, dimensions: Dimensions) -> Value {
    let line = |p: &[Coord]| Value::Array(p.iter().map(|p| coord_value(p, dimensions)).collect());
    let coordinates = match g {
        Geometry::Point(p) => p
            .as_ref()
            .map(|p| coord_value(p, dimensions))
            .unwrap_or_else(|| json!([])),
        Geometry::MultiPoint(p) | Geometry::LineString(p) => line(p),
        Geometry::MultiLineString(p) | Geometry::Polygon(p) => {
            Value::Array(p.iter().map(|p| line(p)).collect())
        }
        Geometry::MultiPolygon(p) => Value::Array(
            p.iter()
                .map(|p| Value::Array(p.iter().map(|p| line(p)).collect()))
                .collect(),
        ),
    };
    json!({"type": g.kind().as_str(), "coordinates": coordinates})
}

/// Converts a [`Dataset`] into a GeoJSON `FeatureCollection` with `TopoBufContext` fields.
///
/// Pass [`CrsOutput::Native`] to emit GeoJSON-shaped coordinates without reprojection.
///
/// # Errors
///
/// Returns an error if `crs_output` is [`CrsOutput::Rfc7946`] on a non-`EPSG:4326` dataset
/// or if serialization fails.
pub fn to_value(ds: &Dataset, crs_output: CrsOutput) -> Result<Value> {
    if crs_output == CrsOutput::Rfc7946 {
        ensure!(
            ds.srid == Some(4326) && ds.wkt.is_empty(),
            "RFC 7946 export requires EPSG:4326; reproject explicitly or use --allow-native-json"
        );
    }
    let mut features = Vec::new();
    for layer in &ds.layers {
        for feature in &layer.features {
            let mut obj = Map::new();
            obj.insert("type".into(), json!("Feature"));
            obj.insert(
                "geometry".into(),
                feature
                    .geometry
                    .as_ref()
                    .map(|g| geometry_value(g, ds.dimensions))
                    .unwrap_or(Value::Null),
            );
            obj.insert(
                "properties".into(),
                serde_json::to_value(&feature.properties)?,
            );
            obj.insert("topobuf:layer".into(), json!(layer.name));
            if feature.geometry.is_none() {
                obj.insert(
                    "topobuf:geometryType".into(),
                    json!(layer.geometry_type.as_i32()),
                );
            }
            if let Some(id) = &feature.id {
                obj.insert("id".into(), serde_json::to_value(id)?);
            }
            features.push(Value::Object(obj));
        }
    }
    let mut value = json!({"type": "FeatureCollection", "features": features});
    value["topobuf:dimensions"] = json!(ds.dimensions);
    value["topobuf:name"] = json!(ds.name);
    value["topobuf:layers"] = json!(
        ds.layers
            .iter()
            .map(|l| json!({"name": l.name, "geometry_type": l.geometry_type}))
            .collect::<Vec<_>>()
    );
    if crs_output == CrsOutput::Native {
        value["topobuf:srid"] = json!(ds.srid);
        if !ds.wkt.is_empty() {
            value["topobuf:wkt"] = json!(ds.wkt);
        }
    }
    write_context(&mut value, ds)?;
    Ok(value)
}

/// The same dataset context is used by every JSON adapter.
pub(crate) fn write_context(root: &mut Value, ds: &Dataset) -> Result<()> {
    root["topobuf:name"] = json!(ds.name);
    root["topobuf:dimensions"] = json!(ds.dimensions);
    root["topobuf:metadata"] = serde_json::to_value(&ds.metadata)?;
    let schemas = crate::columns::schemas(ds, &Limits::default())?
        .iter()
        .map(|s| Ok((s.name.clone(), LayerDefinition::try_from(s)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    root["topobuf:schemas"] = serde_json::to_value(schemas)?;
    root["topobuf:reference"] = serde_json::to_value(ds.reference())?;
    root["topobuf:layers"] = json!(
        ds.layers
            .iter()
            .map(|l| json!({"name": l.name, "geometry_type": l.geometry_type}))
            .collect::<Vec<_>>()
    );
    Ok(())
}

pub(crate) fn read_context(root: &Value, ds: &mut Dataset, limits: &Limits) -> Result<()> {
    if let Some(v) = root.get("topobuf:name") {
        ds.name = v.as_str().context("invalid dataset name")?.to_owned();
    }
    if let Some(v) = root.get("topobuf:metadata") {
        ds.metadata = serde_json::from_value(v.clone()).context("invalid dataset metadata")?;
    }
    if let Some(v) = root.get("topobuf:schemas") {
        ds.schemas = serde_json::from_value(v.clone()).context("invalid layer definitions")?;
    }
    if let Some(v) = root.get("topobuf:reference") {
        let reference: SpatialReference = serde_json::from_value(v.clone())?;
        if let Some(epsg) = ds.srid {
            ensure!(
                reference.epsg() == Some(epsg),
                "CRS context conflicts with EPSG"
            );
        }
        if !ds.wkt.is_empty() {
            ensure!(reference.wkt() == ds.wkt, "CRS context conflicts with WKT");
        }
        ds.set_reference(reference)?;
    }
    if let Some(layers) = root.get("topobuf:layers") {
        let layers = layers
            .as_array()
            .context("topobuf:layers must be an array")?;
        ensure!(layers.len() <= limits.max_layers, "layer limit exceeded");
        let mut remaining: BTreeMap<_, _> = std::mem::take(&mut ds.layers)
            .into_iter()
            .map(|l| (l.name.clone(), l))
            .collect();
        let mut ordered = Vec::new();
        let mut names = BTreeSet::new();
        for schema in layers {
            let name = schema
                .get("name")
                .and_then(Value::as_str)
                .context("layer name required")?
                .to_owned();
            let raw_kind: i32 = schema
                .get("geometry_type")
                .and_then(Value::as_i64)
                .context("geometry_type required")?
                .try_into()?;
            let kind = GeometryKind::try_from(raw_kind)?;
            ensure!(names.insert(name.clone()), "duplicate layer name");
            let layer = remaining.remove(&name).unwrap_or(Layer {
                name,
                geometry_type: kind,
                features: vec![],
            });
            ensure!(layer.geometry_type == kind, "layer type mismatch");
            ordered.push(layer);
        }
        ensure!(remaining.is_empty(), "undeclared layer in features");
        ds.layers = ordered;
    }
    ds.validate(limits)?;
    Ok(())
}
