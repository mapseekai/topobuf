//! Two-pass disk spool: infer a global schema and exact bounds without retaining all rows.
use crate::{
    codec,
    columns::LayerAccumulator,
    coordinates::{self, Float64Codec},
    model::*,
    proto,
    wkb::{self, Dialect, Endian, WkbGeometry},
    EncodeOptions, Result, Writer,
};
use anyhow::{bail, ensure, Context};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufWriter, Read, Seek, Write},
};

mod sort;

// Preserve the original JSON record size for chunk budget decisions even
// though the disk representation now uses a binary prefix and an (id, props) tuple.
fn header_overhead(layer: u32) -> usize {
    const FULL: usize = br#"{"layer_id":0,"geometry_type":0,"id":null,"properties":{}}"#.len();
    FULL - b"[null,{}]".len() + layer.checked_ilog10().unwrap_or(0) as usize
}

/// Disk staging for streaming encoders. Use an empty, seekable store that
/// permits overwriting existing bytes. Runs are sorted in place at write time.
pub struct Spool<S: Read + Write + Seek> {
    storage: BufWriter<S>,
    name: String,
    dimensions: Option<u32>,
    reference: crate::SpatialReference,
    metadata: BTreeMap<String, String>,
    context_name: Option<String>,
    bounds: Option<[Coord; 2]>,
    schemas: Vec<LayerAccumulator>,
    indexes: BTreeMap<String, u32>,
    limits: Limits,
    bytes: u64,
    max_bytes: u64,
    rows: u64,
    extents: sort::Extents,
    run_bytes: usize,
}
impl<S: Read + Write + Seek> Spool<S> {
    pub fn new(
        storage: S,
        name: String,
        dimensions: Option<u32>,
        srid: Option<u32>,
        limits: Limits,
    ) -> Result<Self> {
        if let Some(d) = dimensions {
            ensure!(matches!(d, 2 | 3), "dimensions must be 2 or 3");
        }
        Ok(Self {
            storage: BufWriter::with_capacity(256 << 10, storage),
            name,
            dimensions,
            reference: crate::SpatialReference {
                source_srid: srid,
                ..Default::default()
            },
            metadata: BTreeMap::new(),
            context_name: None,
            bounds: None,
            schemas: vec![],
            indexes: BTreeMap::new(),
            limits,
            bytes: 0,
            max_bytes: 16 * 1024 * 1024 * 1024,
            rows: 0,
            extents: Default::default(),
            run_bytes: sort::RUN_BYTES,
        })
    }
    pub fn reference(&self) -> &crate::SpatialReference {
        &self.reference
    }
    pub fn dimensions(&self) -> Option<u32> {
        self.dimensions
    }
    pub fn set_reference(&mut self, reference: crate::SpatialReference) -> Result<()> {
        reference.validate()?;
        if let (Some(a), Some(b)) = (self.reference.source_srid, reference.source_srid) {
            ensure!(a == b, "mixed source SRIDs");
        }
        let old = &self.reference;
        if old.epsg.is_some() {
            ensure!(
                reference.epsg.is_none() || reference.epsg == old.epsg,
                "mixed EPSG definitions"
            );
            ensure!(reference.wkt.is_empty(), "mixed CRS definitions");
        }
        if !old.wkt.is_empty() {
            ensure!(
                reference.epsg.is_none() && (reference.wkt.is_empty() || reference.wkt == old.wkt),
                "mixed WKT definitions"
            );
        }
        if let (Some(a), Some(b)) = (&old.authority, &reference.authority) {
            ensure!(a == b, "mixed CRS authorities");
        }
        self.reference.epsg = self.reference.epsg.or(reference.epsg);
        self.reference.source_srid = self.reference.source_srid.or(reference.source_srid);
        if !reference.wkt.is_empty() {
            self.reference.wkt = reference.wkt;
        }
        if reference.authority.is_some() {
            self.reference.authority = reference.authority;
        }
        self.reference.validate()
    }
    pub fn declare_layer(
        &mut self,
        name: &str,
        kind: i32,
        schema: Option<crate::LayerDefinition>,
    ) -> Result<()> {
        kind_name(kind)?;
        let index = if let Some(id) = self.indexes.get(name) {
            *id as usize
        } else {
            ensure!(
                self.schemas.len() < self.limits.max_layers,
                "layer schema limit exceeded"
            );
            let id = self.schemas.len();
            self.indexes.insert(name.to_owned(), id as u32);
            self.schemas
                .push(LayerAccumulator::new(name.to_owned(), kind));
            id
        };
        let accumulator = &mut self.schemas[index];
        ensure!(
            accumulator.geometry_type == kind,
            "layer geometry type conflict"
        );
        if let Some(s) = schema {
            if let Some(previous) = &accumulator.declared {
                ensure!(previous == &s, "conflicting declared schemas");
            }
            accumulator.declared = Some(s);
        }
        Ok(())
    }
    pub fn observe_context(&mut self, ds: &Dataset, dimensions: Option<u32>) -> Result<()> {
        self.set_reference(ds.reference())?;
        if let Some(d) = dimensions {
            ensure!(
                matches!(d, 2 | 3) && self.dimensions.is_none_or(|old| old == d),
                "mixed source dimensions"
            );
            self.dimensions = Some(d);
        }
        if !ds.name.is_empty() {
            ensure!(
                self.context_name
                    .as_ref()
                    .is_none_or(|name| name == &ds.name),
                "conflicting dataset names"
            );
            self.context_name = Some(ds.name.clone());
            self.name = ds.name.clone();
        }
        for (key, value) in &ds.metadata {
            ensure!(
                self.metadata.get(key).is_none_or(|old| old == value),
                "conflicting dataset metadata"
            );
            self.metadata.insert(key.clone(), value.clone());
        }
        for layer in &ds.layers {
            self.declare_layer(
                &layer.name,
                layer.geometry_type,
                ds.schemas.get(&layer.name).cloned(),
            )?;
        }
        Ok(())
    }
    pub fn set_max_bytes(&mut self, max_bytes: u64) {
        self.max_bytes = max_bytes;
    }
    pub fn rows(&self) -> u64 {
        self.rows
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn push_wkb(
        &mut self,
        base_layer: &str,
        bytes: Option<&[u8]>,
        id: Option<FeatureId>,
        properties: Properties,
        null_kind: Option<i32>,
    ) -> Result<()> {
        let parsed = bytes.map(|b| wkb::decode(b, &self.limits)).transpose()?;
        let kind = parsed
            .as_ref()
            .map(|g| g.geometry.kind())
            .or(null_kind)
            .context("NULL geometry requires an explicit geometry-type hint")?;
        let dimensions = parsed.as_ref().map(|g| g.dimensions);
        let srid = parsed.as_ref().and_then(|g| g.srid);
        let feature = Feature {
            id,
            properties,
            geometry: parsed.map(|g| g.geometry),
        };
        let layer = format!("{base_layer}/{}", kind_name(kind)?);
        self.push_feature(&layer, kind, feature, dimensions, srid)
    }

    pub fn push_feature(
        &mut self,
        layer: &str,
        kind: i32,
        feature: Feature,
        dimensions: Option<u32>,
        srid: Option<u32>,
    ) -> Result<()> {
        kind_name(kind)?;
        if let Some(d) = dimensions {
            if let Some(previous) = self.dimensions {
                ensure!(previous == d, "mixed dimensions in source stream");
            }
            ensure!(matches!(d, 2 | 3), "dimensions must be 2 or 3");
            self.dimensions = Some(d);
        }
        if let (Some(a), Some(b)) = (self.reference.source_srid, srid) {
            ensure!(a == b, "mixed SRIDs in source stream; reproject explicitly");
        }
        self.reference.source_srid = self.reference.source_srid.or(srid);
        let d = self.dimensions.unwrap_or(2);
        if let Some(g) = &feature.geometry {
            ensure!(
                g.kind() == kind,
                "geometry kind differs from declared layer type"
            );
            validate_geometry(g, d, &self.limits)?;
            g.visit(&mut |p| extend_bounds(&mut self.bounds, p, d));
        }
        let index = if let Some(id) = self.indexes.get(layer) {
            *id
        } else {
            ensure!(
                self.schemas.len() < self.limits.max_layers,
                "layer count limit exceeded"
            );
            let id = self.schemas.len() as u32;
            self.indexes.insert(layer.to_owned(), id);
            self.schemas
                .push(LayerAccumulator::new(layer.to_owned(), kind));
            id
        };
        ensure!(
            self.schemas[index as usize].geometry_type == kind,
            "same layer name used for different geometry types"
        );
        self.schemas[index as usize].observe(&feature, &self.limits)?;
        let mut estimate = 256usize;
        for (k, v) in &feature.properties {
            let len = k
                .len()
                .checked_add(v.as_str().map_or(64, str::len))
                .context("property size overflow")?;
            estimate = estimate
                .checked_add(len.checked_mul(6).context("property size overflow")?)
                .context("property size overflow")?;
        }
        ensure!(
            estimate <= self.limits.max_proto_bytes,
            "one feature's property data exceeds spool record budget"
        );
        let xy = crate::spatial::center(&feature).unwrap_or([f64::INFINITY; 2]);
        let Feature {
            id,
            geometry,
            properties,
        } = feature;
        let header = serde_json::to_vec(&(id, properties))?;
        let body = if let Some(geometry) = geometry {
            wkb::encode(
                &WkbGeometry {
                    geometry,
                    dimensions: d,
                    srid: self.reference.source_srid,
                },
                Dialect::Ewkb,
                Endian::Little,
            )?
        } else {
            vec![]
        };
        ensure!(
            header.len() + header_overhead(index) <= self.limits.max_proto_bytes
                && body.len() <= self.limits.max_input_bytes,
            "spool record byte limit exceeded"
        );
        let size = (sort::PREFIX as u64)
            .checked_add(header.len() as u64)
            .and_then(|v| v.checked_add(body.len() as u64))
            .context("spool size overflow")?;
        self.bytes = self
            .bytes
            .checked_add(size)
            .context("spool size overflow")?;
        ensure!(
            self.bytes <= self.max_bytes,
            "temporary spool disk budget exceeded"
        );
        self.storage
            .write_all(&u32::try_from(header.len())?.to_le_bytes())?;
        self.storage
            .write_all(&u32::try_from(body.len())?.to_le_bytes())?;
        self.storage.write_all(&index.to_le_bytes())?;
        self.storage.write_all(&xy[0].to_le_bytes())?;
        self.storage.write_all(&xy[1].to_le_bytes())?;
        self.storage.write_all(&header)?;
        self.storage.write_all(&body)?;
        self.extents.observe(index, xy);
        self.rows += 1;
        Ok(())
    }

    pub fn write_to<W: Write>(self, output: W, options: &EncodeOptions) -> Result<W> {
        ensure!(
            options.chunk_features > 0 && options.chunk_coordinates > 0,
            "chunk limits must be positive"
        );
        let d = self.dimensions.unwrap_or(2);
        let q = Float64Codec::new(d)?;
        let mut bbox = None;
        if let Some(bounds) = self.bounds {
            for p in bounds {
                coordinates::extend_bounds(&mut bbox, &q.encode(&p)?, d);
            }
        }
        let metadata = proto::DatasetMetadata {
            name: self.name,
            dimensions: d,
            coordinate_encoding: proto::CoordinateEncoding::Float64Bits as i32,
            bbox,
            crs: self.reference.to_proto()?,
            metadata: self.metadata,
            layers: self
                .schemas
                .iter()
                .enumerate()
                .map(|(i, s)| s.finish(i as u32))
                .collect(),
        };
        codec::validate_metadata(&metadata, &options.limits)?;
        let mut storage = self.storage.into_inner().map_err(|e| e.into_error())?;
        storage.flush()?;
        let mut merge = sort::Merge::new(
            storage,
            self.bytes,
            self.extents,
            options.partition,
            self.limits.clone(),
            self.run_bytes,
        )?;
        let writer = Writer::new(output, metadata, options.clone())?;
        let mut buf = Vec::new();
        let records = (0..self.rows).map(|_| -> Result<_> {
            let h = merge.pop(&mut buf)?.context("missing spool record")?;
            let (header, b) = buf.split_at(h.header);
            let (id, properties) = serde_json::from_slice(header)?;
            let geometry = if b.is_empty() {
                None
            } else {
                Some(wkb::decode(b, &self.limits)?.geometry)
            };
            Ok((
                h.layer,
                Feature {
                    geometry,
                    id,
                    properties,
                },
                buf.len() + header_overhead(h.layer),
            ))
        });
        crate::container::write_records(writer, options, records)
    }
}
/// Read a line without allocating beyond the supplied bound, including its newline.
pub fn read_line_limited<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    output: &mut Vec<u8>,
) -> Result<bool> {
    output.clear();
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Ok(!output.is_empty());
        }
        let n = buf
            .iter()
            .position(|b| *b == b'\n')
            .map_or(buf.len(), |i| i + 1);
        let done = buf[n - 1] == b'\n';
        if output.len().checked_add(n).is_none_or(|v| v > max_bytes) {
            bail!("NDJSON/hex line exceeds input record limit");
        }
        output.extend_from_slice(&buf[..n]);
        reader.consume(n);
        if done {
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{encode, Partition};
    use std::io::Cursor;

    #[test]
    fn external_runs_match_in_memory_bytes_for_all_orders() -> Result<()> {
        let mut ds = Dataset {
            name: "external".into(),
            dimensions: 3,
            ..Default::default()
        };
        for l in 0..12 {
            let mut layer = Layer {
                name: format!("L{l}"),
                geometry_type: 1,
                features: vec![],
            };
            for i in 0..37 {
                let x = match i % 7 {
                    0 => f64::MAX,
                    1 => -f64::MAX,
                    2 => -0.,
                    _ => 1.0f64.next_up(),
                };
                let geometry = match i % 11 {
                    0 => None,
                    1 => Some(Geometry::Point(None)),
                    _ => Some(Geometry::Point(Some([
                        x,
                        ((i * 7 + l) % 9) as f64,
                        f64::from_bits(1),
                    ]))),
                };
                let mut properties = Properties::new();
                properties.insert(
                    "label".into(),
                    serde_json::json!("a".repeat(if i == 17 { 4096 } else { i % 4 })),
                );
                layer.features.push(Feature {
                    geometry,
                    id: Some(FeatureId::Unsigned(i as u64)),
                    properties,
                });
            }
            ds.layers.push(layer);
        }
        for partition in [Partition::Spatial, Partition::Layer, Partition::Sequential] {
            let options = EncodeOptions {
                partition,
                chunk_features: 19,
                ..Default::default()
            };
            let expected = encode(&ds, &options)?;
            // Force ties across runs, oversized singleton records, and partial
            // prefixes at the boundary of a run.
            for run_bytes in [127, 1024, 8192] {
                let mut s = Spool::new(
                    Cursor::new(Vec::new()),
                    ds.name.clone(),
                    Some(3),
                    None,
                    Limits::default(),
                )?;
                s.run_bytes = run_bytes;
                for i in 0..37 {
                    for l in &ds.layers {
                        s.push_feature(&l.name, 1, l.features[i].clone(), Some(3), None)?;
                    }
                }
                let result = s.write_to(Vec::new(), &options)?;
                assert!(result == expected, "{partition:?}, run size {run_bytes}");
            }
        }
        Ok(())
    }
    #[test]
    fn spool_header_preserves_chunk_accounting() {
        for id in [0, 9, 10, 99, 100, 4095] {
            let old =
                serde_json::json!({"layer_id":id,"geometry_type":6,"id":"z","properties":{"x":1}});
            let new = serde_json::json!(["z",{"x":1}]);
            assert_eq!(
                old.to_string().len(),
                new.to_string().len() + header_overhead(id)
            );
        }
    }
}
