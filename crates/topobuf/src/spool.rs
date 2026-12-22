//! Two-pass disk spool for streaming encoders.
//!
//! Infers a global schema and exact bounds without retaining all feature rows in memory.

use crate::{
    EncodeOptions, LayerDefinition, Result, SpatialReference, Writer, codec,
    columns::LayerAccumulator,
    coordinates::{self, Float64Codec},
    error::{ResultExt, bail, ensure},
    model::{
        Coord, Dataset, Dimensions, Feature, FeatureId, GeometryKind, Limits, Properties,
        extend_bounds, validate_geometry,
    },
    proto,
    wkb::{self, Dialect, Endian, WkbGeometry},
};
use std::{
    collections::BTreeMap,
    fmt,
    io::{BufRead, BufWriter, Read, Seek, Write},
};

mod sort;

// Preserve the original JSON record size for chunk budget decisions even
// though the disk representation now uses a binary prefix and an (id, props) tuple.
fn header_overhead(layer: u32) -> usize {
    const FULL: usize = br#"{"layer_id":0,"geometry_type":0,"id":null,"properties":{}}"#.len();
    FULL - b"[null,{}]".len() + layer.checked_ilog10().unwrap_or(0) as usize
}

/// Configuration options for constructing a [`Spool`].
#[derive(Debug, Clone)]
pub struct SpoolOptions {
    /// Dataset name written into the output header.
    pub name: String,
    /// Explicit coordinate dimensionality, if known ahead of time.
    pub dimensions: Option<Dimensions>,
    /// Optional source SRID hint preserved in CRS metadata.
    pub srid: Option<u32>,
    /// Resource limits enforced while staging records.
    pub limits: Limits,
    /// Maximum number of bytes permitted in the backing temporary store.
    pub max_bytes: u64,
}

impl Default for SpoolOptions {
    fn default() -> Self {
        Self {
            name: String::new(),
            dimensions: None,
            srid: None,
            limits: Limits::default(),
            max_bytes: 16 * 1024 * 1024 * 1024,
        }
    }
}

/// Disk staging for streaming encoders.
///
/// Provide an empty, seekable store that permits overwriting existing bytes.
/// Runs are sorted in place when [`Self::write_to`] runs.
pub struct Spool<S: Write> {
    storage: BufWriter<S>,
    name: String,
    dimensions: Option<Dimensions>,
    reference: SpatialReference,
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

impl<S: Write> fmt::Debug for Spool<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spool")
            .field("name", &self.name)
            .field("dimensions", &self.dimensions)
            .field("layers", &self.schemas.len())
            .field("rows", &self.rows)
            .field("bytes", &self.bytes)
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}

impl<S: Read + Write + Seek> Spool<S> {
    /// Creates a new [`Spool`] backed by `storage` and configured with `options`.
    ///
    /// # Errors
    ///
    /// Returns an error if `options.srid` is `Some(0)`.
    pub fn new(storage: S, options: SpoolOptions) -> Result<Self> {
        let reference = SpatialReference::new(None, String::new(), options.srid, None)?;
        Ok(Self {
            storage: BufWriter::with_capacity(256 << 10, storage),
            name: options.name,
            dimensions: options.dimensions,
            reference,
            metadata: BTreeMap::new(),
            context_name: None,
            bounds: None,
            schemas: vec![],
            indexes: BTreeMap::new(),
            limits: options.limits,
            bytes: 0,
            max_bytes: options.max_bytes,
            rows: 0,
            extents: sort::Extents::default(),
            run_bytes: sort::RUN_BYTES,
        })
    }

    /// Returns the accumulated CRS provenance.
    #[must_use]
    pub fn reference(&self) -> &SpatialReference {
        &self.reference
    }

    /// Returns the resolved or declared coordinate dimensionality, if known.
    #[must_use]
    pub fn dimensions(&self) -> Option<Dimensions> {
        self.dimensions
    }

    /// Merges CRS provenance into the spool after checking consistency.
    ///
    /// # Errors
    ///
    /// Returns an error if `reference` is invalid or conflicts with previously seen CRS fields.
    pub fn set_reference(&mut self, reference: SpatialReference) -> Result<()> {
        reference.validate()?;
        if let (Some(a), Some(b)) = (self.reference.source_srid(), reference.source_srid()) {
            ensure!(a == b, "mixed source SRIDs");
        }
        let old = &self.reference;
        if old.epsg().is_some() {
            ensure!(
                reference.epsg().is_none() || reference.epsg() == old.epsg(),
                "mixed EPSG definitions"
            );
            ensure!(reference.wkt().is_empty(), "mixed CRS definitions");
        }
        if !old.wkt().is_empty() {
            ensure!(
                reference.epsg().is_none()
                    && (reference.wkt().is_empty() || reference.wkt() == old.wkt()),
                "mixed WKT definitions"
            );
        }
        if let (Some(a), Some(b)) = (old.authority(), reference.authority()) {
            ensure!(a == b, "mixed CRS authorities");
        }
        let epsg = old.epsg().or(reference.epsg());
        let source_srid = old.source_srid().or(reference.source_srid());
        let wkt = if reference.wkt().is_empty() {
            old.wkt().to_owned()
        } else {
            reference.wkt().to_owned()
        };
        let authority = reference
            .authority()
            .cloned()
            .or_else(|| old.authority().cloned());
        self.reference = SpatialReference::new(epsg, wkt, source_srid, authority)?;
        Ok(())
    }

    /// Declares a layer name, geometry kind, and optional explicit schema.
    ///
    /// # Errors
    ///
    /// Returns an error if the layer count limit is exceeded or the declaration conflicts
    /// with an existing layer.
    pub fn declare_layer(
        &mut self,
        name: &str,
        kind: GeometryKind,
        schema: Option<LayerDefinition>,
    ) -> Result<()> {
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

    /// Imports dataset-level context, metadata, CRS, and layer declarations from `ds`.
    ///
    /// # Errors
    ///
    /// Returns an error if any field conflicts with previously observed context.
    pub fn observe_context(&mut self, ds: &Dataset, dimensions: Option<Dimensions>) -> Result<()> {
        self.set_reference(ds.reference())?;
        if let Some(d) = dimensions {
            ensure!(
                self.dimensions.is_none_or(|old| old == d),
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

    /// Updates the maximum disk byte budget permitted for staged records.
    pub fn set_max_bytes(&mut self, max_bytes: u64) {
        self.max_bytes = max_bytes;
    }

    /// Returns the number of rows staged so far.
    #[must_use]
    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// Returns the total byte count written to the backing store so far.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Decodes an optional WKB/EWKB payload and appends it as a feature row.
    ///
    /// # Errors
    ///
    /// Returns an error if WKB decoding fails, a `NULL` geometry lacks `null_kind`,
    /// or staging exceeds limits.
    pub fn push_wkb(
        &mut self,
        base_layer: &str,
        bytes: Option<&[u8]>,
        id: Option<FeatureId>,
        properties: Properties,
        null_kind: Option<GeometryKind>,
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
        let layer = format!("{base_layer}/{}", kind.as_str());
        self.push_feature(&layer, kind, feature, dimensions, srid)
    }

    /// Validates and appends a single feature row into the backing spool.
    ///
    /// # Errors
    ///
    /// Returns an error if dimensions, SRIDs, geometry types, schemas, or byte budgets conflict.
    pub fn push_feature(
        &mut self,
        layer: &str,
        kind: GeometryKind,
        feature: Feature,
        dimensions: Option<Dimensions>,
        srid: Option<u32>,
    ) -> Result<()> {
        if let Some(d) = dimensions {
            if let Some(previous) = self.dimensions {
                ensure!(previous == d, "mixed dimensions in source stream");
            }
            self.dimensions = Some(d);
        }
        if let (Some(a), Some(b)) = (self.reference.source_srid(), srid) {
            ensure!(a == b, "mixed SRIDs in source stream; reproject explicitly");
        }
        if srid.is_some() && self.reference.source_srid().is_none() {
            let epsg = self.reference.epsg();
            let wkt = self.reference.wkt().to_owned();
            let authority = self.reference.authority().cloned();
            self.reference = SpatialReference::new(epsg, wkt, srid, authority)?;
        }
        let d = self.dimensions.unwrap_or(Dimensions::Xy);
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
                    srid: self.reference.source_srid(),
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
        crate::budget::require(
            self.bytes <= self.max_bytes,
            "temporary spool disk budget exceeded",
        )?;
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

    /// Sorts staged records according to `options.partition` and writes a TopoBuf container.
    ///
    /// # Errors
    ///
    /// Returns an error if metadata validation, sorting, decoding staged records, or writing fails.
    pub fn write_to<W: Write>(self, output: W, options: &EncodeOptions) -> Result<W> {
        ensure!(
            options.chunk_features > 0 && options.chunk_coordinates > 0,
            "chunk limits must be positive"
        );
        let d = self.dimensions.unwrap_or(Dimensions::Xy);
        let q = Float64Codec::new(d);
        let mut bbox = None;
        if let Some(bounds) = self.bounds {
            for p in bounds {
                coordinates::extend_bounds(&mut bbox, &q.encode(&p)?, d);
            }
        }
        let metadata = proto::DatasetMetadata {
            name: self.name,
            dimensions: d.as_u32(),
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

/// Reads a single line without allocating beyond `max_bytes`, including its trailing newline.
///
/// # Errors
///
/// Returns an error if the line exceeds `max_bytes` or reading fails.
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
    use crate::{
        Partition, encode,
        model::{Geometry, Layer},
    };
    use std::io::Cursor;

    #[test]
    fn external_runs_match_in_memory_bytes_for_all_orders() -> Result<()> {
        let mut ds = Dataset {
            name: "external".into(),
            dimensions: Dimensions::Xyz,
            ..Default::default()
        };
        for l in 0..12 {
            let mut layer = Layer {
                name: format!("L{l}"),
                geometry_type: GeometryKind::Point,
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
                    SpoolOptions {
                        name: ds.name.clone(),
                        dimensions: Some(Dimensions::Xyz),
                        ..Default::default()
                    },
                )?;
                s.run_bytes = run_bytes;
                for i in 0..37 {
                    for l in &ds.layers {
                        s.push_feature(
                            &l.name,
                            GeometryKind::Point,
                            l.features[i].clone(),
                            Some(Dimensions::Xyz),
                            None,
                        )?;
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
