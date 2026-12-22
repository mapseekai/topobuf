//! TOPB/TCHK/TEND container, independent compressed chunks, and seekable index.

mod compression;
mod reader;
mod writer;

pub use compression::Compression;
pub(crate) use compression::decompress;
pub use reader::{Reader, ValidationReport};
pub use writer::Writer;

use crate::{
    Error, Partition, Result,
    codec::{self, ChunkInput},
    error::ensure,
    model::{Dataset, Feature, Geometry, Limits},
};
use std::{
    collections::BTreeMap,
    io::{self, Cursor, Write},
};

/// Size of the fixed `TOPB` file header in bytes.
pub const HEADER_SIZE: u64 = 16;
/// Size of each `TCHK` chunk frame header in bytes.
pub const FRAME_SIZE: u64 = 32;
/// Size of the fixed `TEND` file footer in bytes.
pub const FOOTER_SIZE: u64 = 24;
/// Maximum codec framing overhead permitted beyond `2 * max_proto_bytes`.
pub const MAX_COMPRESSED_OVERHEAD: u64 = 1024;
/// Maximum total frame size overhead (`FRAME_SIZE + MAX_COMPRESSED_OVERHEAD`).
pub const MAX_FRAME_OVERHEAD: u64 = FRAME_SIZE + MAX_COMPRESSED_OVERHEAD;

/// Encoding parameters shared by [`Writer`], [`write_dataset`], and [`encode`].
#[derive(Debug, Clone)]
pub struct EncodeOptions {
    /// Physical feature layout strategy across chunks.
    pub partition: Partition,
    /// Frame compression codec or writer policy.
    pub compression: Compression,
    /// Target maximum number of features per chunk.
    pub chunk_features: usize,
    /// Target maximum number of coordinates per chunk.
    pub chunk_coordinates: usize,
    /// Resource limits enforced during encoding and self-verification.
    pub limits: Limits,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            partition: Partition::default(),
            compression: Compression::Zstd,
            chunk_features: 10_000,
            chunk_coordinates: 250_000,
            limits: Limits::default(),
        }
    }
}

pub(crate) fn u32_at(b: &[u8], i: usize) -> Result<u32> {
    let bytes: [u8; 4] = b
        .get(i..i + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| Error::format("truncated uint32 field"))?;
    Ok(u32::from_le_bytes(bytes))
}

pub(crate) fn u64_at(b: &[u8], i: usize) -> Result<u64> {
    let bytes: [u8; 8] = b
        .get(i..i + 8)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| Error::format("truncated uint64 field"))?;
    Ok(u64::from_le_bytes(bytes))
}

/// Writes an entire in-memory [`Dataset`] to `output` and returns `output`.
///
/// # Errors
///
/// Returns an error if validation fails, a single feature exceeds chunk limits,
/// encoding exceeds `options.limits`, or writing to `output` fails.
pub fn write_dataset<W: Write>(output: W, dataset: &Dataset, options: &EncodeOptions) -> Result<W> {
    ensure!(
        options.chunk_features > 0 && options.chunk_coordinates > 0,
        "chunk limits must be positive"
    );
    let mut writer = Writer::new(output, codec::metadata(dataset, options)?, options.clone())?;
    if options.partition != Partition::Sequential {
        let mut plan = Vec::with_capacity(dataset.layers.iter().map(|l| l.features.len()).sum());
        for (id, layer) in dataset.layers.iter().enumerate() {
            plan.extend(
                layer
                    .features
                    .iter()
                    .enumerate()
                    .map(|(i, f)| crate::spatial::Row::new(id as u32, i as u64, f)),
            );
        }
        crate::spatial::order(&mut plan, options.partition, dataset.layers.len());
        let records = plan.into_iter().map(|r| {
            Ok((
                r.layer,
                dataset.layers[r.layer as usize].features[r.offset as usize].clone(),
                0,
            ))
        });
        return write_records(writer, options, records);
    }
    for (layer_id, layer) in dataset.layers.iter().enumerate() {
        let mut start = 0;
        while start < layer.features.len() {
            let mut end = start;
            let mut coordinates = 0usize;
            while end < layer.features.len() && end - start < options.chunk_features {
                let n = layer.features[end]
                    .geometry
                    .as_ref()
                    .map_or(0, Geometry::coordinate_count);
                ensure!(
                    n <= options.chunk_coordinates,
                    "one feature exceeds chunk coordinate budget; raise the budget explicitly"
                );
                if end > start && coordinates + n > options.chunk_coordinates {
                    break;
                }
                coordinates += n;
                end += 1;
            }
            writer.write_batch(&[ChunkInput {
                layer_id: layer_id.try_into()?,
                row_start: start as u64,
                features: &layer.features[start..end],
            }])?;
            start = end;
        }
    }
    writer.finish()
}

pub(crate) fn write_records<W: Write>(
    mut writer: Writer<W>,
    options: &EncodeOptions,
    records: impl Iterator<Item = Result<(u32, Feature, usize)>>,
) -> Result<W> {
    let mut rows = vec![0; writer.metadata().layers.len()];
    let mut groups = BTreeMap::<u32, Vec<Feature>>::new();
    let (mut count, mut coords, mut bytes) = (0, 0, 0usize);
    for record in records {
        let (id, f, size) = record?;
        let n = f.geometry.as_ref().map_or(0, Geometry::coordinate_count);
        ensure!(
            n <= options.chunk_coordinates,
            "one feature exceeds chunk coordinate budget"
        );
        if count > 0
            && (count >= options.chunk_features
                || n > options.chunk_coordinates - coords
                || bytes.saturating_add(size) > options.limits.max_proto_bytes / 2
                || (options.partition != Partition::Spatial && !groups.contains_key(&id)))
        {
            flush(&mut writer, &mut groups, &mut rows)?;
            (count, coords, bytes) = (0, 0, 0);
        }
        groups.entry(id).or_default().push(f);
        count += 1;
        coords += n;
        bytes += size;
    }
    if count > 0 {
        flush(&mut writer, &mut groups, &mut rows)?;
    }
    writer.finish()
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

struct BoundedVec {
    bytes: Vec<u8>,
    max: usize,
}

impl Write for BoundedVec {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self
            .bytes
            .len()
            .checked_add(b.len())
            .is_none_or(|n| n > self.max)
        {
            return Err(io::Error::other(
                "in-memory output budget exceeded; use write_dataset",
            ));
        }
        self.bytes.extend_from_slice(b);
        Ok(b.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Encodes `dataset` into a bounded in-memory byte vector.
///
/// # Errors
///
/// Returns an error if validation fails or output exceeds `options.limits.max_input_bytes`.
pub fn encode(dataset: &Dataset, options: &EncodeOptions) -> Result<Vec<u8>> {
    Ok(write_dataset(
        BoundedVec {
            bytes: vec![],
            max: options.limits.max_input_bytes,
        },
        dataset,
        options,
    )?
    .bytes)
}

/// Decodes a complete TopoBuf file from an in-memory byte slice.
///
/// # Errors
///
/// Returns an error if `bytes` exceeds `limits.max_input_bytes`, fails framing or checksum
/// verification, or violates structural invariants.
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Dataset> {
    ensure!(
        bytes.len() <= limits.max_input_bytes,
        "in-memory input limit exceeded; use Reader"
    );
    Reader::open(Cursor::new(bytes), limits.clone())?.read_all()
}
