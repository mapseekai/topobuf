//! Two-pass disk spool: infer a global schema and exact bounds without retaining all rows.
use crate::{
    codec::{self, ChunkInput},
    columns::LayerAccumulator,
    coordinates::{self, Float64Codec},
    model::*,
    proto,
    wkb::{self, Dialect, Endian, WkbGeometry},
    EncodeOptions, Result, Writer,
};
use anyhow::{bail, ensure, Context};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{BufRead, Read, Seek, SeekFrom, Write},
};

#[derive(Serialize, Deserialize)]
struct RecordHeader {
    layer_id: u32,
    geometry_type: i32,
    id: Option<FeatureId>,
    properties: Properties,
}

pub struct Spool<S: Read + Write + Seek> {
    storage: S,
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
            storage,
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
        let Feature {
            id,
            geometry,
            properties,
        } = feature;
        let header = serde_json::to_vec(&RecordHeader {
            layer_id: index,
            geometry_type: kind,
            id,
            properties,
        })?;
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
            header.len() <= self.limits.max_proto_bytes
                && body.len() <= self.limits.max_input_bytes,
            "spool record byte limit exceeded"
        );
        let size = 8u64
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
        self.storage.write_all(&header)?;
        self.storage.write_all(&body)?;
        self.rows += 1;
        Ok(())
    }

    pub fn write_to<W: Write>(mut self, output: W, options: &EncodeOptions) -> Result<W> {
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
        let mut rows = vec![0; metadata.layers.len()];
        let mut writer = Writer::new(output, metadata, options.clone())?;
        self.storage.flush()?;
        self.storage.seek(SeekFrom::Start(0))?;
        let mut groups: BTreeMap<u32, Vec<Feature>> = BTreeMap::new();
        let mut feature_count = 0;
        let mut coordinate_count = 0;
        let mut input_bytes = 0usize;
        loop {
            let mut lens = [0u8; 8];
            if self.storage.read(&mut lens[..1])? == 0 {
                break;
            }
            self.storage.read_exact(&mut lens[1..])?;
            let hl = u32::from_le_bytes(lens[..4].try_into().unwrap()) as usize;
            let bl = u32::from_le_bytes(lens[4..].try_into().unwrap()) as usize;
            ensure!(
                hl <= self.limits.max_proto_bytes && bl <= self.limits.max_input_bytes,
                "corrupt spool record length"
            );
            let mut h = vec![0; hl];
            let mut b = vec![0; bl];
            self.storage.read_exact(&mut h)?;
            self.storage.read_exact(&mut b)?;
            let header: RecordHeader = serde_json::from_slice(&h)?;
            let geometry = if b.is_empty() {
                None
            } else {
                Some(wkb::decode(&b, &self.limits)?.geometry)
            };
            let n = geometry.as_ref().map_or(0, Geometry::coordinate_count);
            ensure!(
                n <= options.chunk_coordinates,
                "one feature exceeds chunk coordinate budget"
            );
            if feature_count > 0
                && (feature_count >= options.chunk_features
                    || coordinate_count + n > options.chunk_coordinates
                    || input_bytes + hl + bl > options.limits.max_proto_bytes / 2)
            {
                flush(&mut writer, &mut groups, &mut rows)?;
                feature_count = 0;
                coordinate_count = 0;
                input_bytes = 0;
            }
            groups.entry(header.layer_id).or_default().push(Feature {
                geometry,
                id: header.id,
                properties: header.properties,
            });
            feature_count += 1;
            coordinate_count += n;
            input_bytes += hl + bl;
        }
        if feature_count > 0 {
            flush(&mut writer, &mut groups, &mut rows)?;
        }
        writer.finish()
    }
}
fn flush<W: Write>(
    writer: &mut Writer<W>,
    groups: &mut BTreeMap<u32, Vec<Feature>>,
    rows: &mut [u64],
) -> Result<()> {
    let inputs: Vec<_> = groups
        .iter()
        .map(|(id, features)| ChunkInput {
            layer_id: *id,
            row_start: rows[*id as usize],
            features,
        })
        .collect();
    writer.write_batch(&inputs)?;
    for (id, features) in groups.iter() {
        rows[*id as usize] += features.len() as u64;
    }
    groups.clear();
    Ok(())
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
