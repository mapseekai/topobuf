//! TOPB/TCHK/TEND container, independent compressed chunks, seekable index.
use crate::{
    codec::{self, ChunkInput, DecodedChunk},
    coordinates,
    model::*,
    proto,
    wire::{self, MessageKind},
    Result,
};
use anyhow::{bail, ensure, Context};
use prost::Message;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{self, Cursor, Read, Seek, SeekFrom, Write},
    str::FromStr,
};

pub const HEADER_SIZE: u64 = 16;
pub const FRAME_SIZE: u64 = 32;
pub const FOOTER_SIZE: u64 = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Compression {
    None = 0,
    Gzip = 1,
    Brotli = 2,
    Zstd = 3,
    ShuffleZstd = 4,
    /// Writer policy only. Each frame stores codec 3 or 4, never 255.
    AutoZstd = 255,
}
impl TryFrom<u8> for Compression {
    type Error = anyhow::Error;
    fn try_from(v: u8) -> Result<Self> {
        match v {
            0 => Ok(Self::None),
            1 => Ok(Self::Gzip),
            2 => Ok(Self::Brotli),
            3 => Ok(Self::Zstd),
            4 => Ok(Self::ShuffleZstd),
            _ => bail!("unknown compression codec {v}"),
        }
    }
}
impl FromStr for Compression {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "none" => Ok(Self::None),
            "gzip" => Ok(Self::Gzip),
            "brotli" => Ok(Self::Brotli),
            "zstd" => Ok(Self::Zstd),
            "auto-zstd" => Ok(Self::AutoZstd),
            "shuffle-zstd" => Ok(Self::ShuffleZstd),
            _ => bail!("compression must be none, gzip, brotli, zstd, shuffle-zstd, or auto-zstd"),
        }
    }
}
impl fmt::Display for Compression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "none",
            Self::Gzip => "gzip",
            Self::Brotli => "brotli",
            Self::Zstd => "zstd",
            Self::AutoZstd => "auto-zstd",
            Self::ShuffleZstd => "shuffle-zstd",
        })
    }
}
#[derive(Debug, Clone)]
pub struct EncodeOptions {
    // Coordinates are always bit-exact FLOAT64_BITS; no precision-reducing options.
    pub partition: crate::Partition,
    pub compression: Compression,
    pub chunk_features: usize,
    pub chunk_coordinates: usize,
    pub limits: Limits,
}
impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            partition: crate::Partition::default(),
            compression: Compression::Zstd,
            chunk_features: 10_000,
            chunk_coordinates: 250_000,
            limits: Limits::default(),
        }
    }
}
fn encode_message<M: Message>(m: &M, kind: MessageKind, limits: &Limits) -> Result<Vec<u8>> {
    crate::budget::require(
        m.encoded_len() <= limits.max_proto_bytes,
        "protobuf encoded size limit exceeded; reduce chunk size",
    )?;
    let bytes = m.encode_to_vec();
    wire::preflight(&bytes, kind, limits)?;
    Ok(bytes)
}
fn compress(bytes: &[u8], codec: Compression) -> Result<Vec<u8>> {
    Ok(match codec {
        Compression::None => bytes.to_vec(),
        Compression::Gzip => {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
            e.write_all(bytes)?;
            e.finish()?
        }
        Compression::Brotli => {
            let mut out = Vec::new();
            {
                let mut e = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
                e.write_all(bytes)?;
            }
            out
        }
        Compression::AutoZstd => bail!("auto-zstd is not a frame codec"),
        Compression::Zstd | Compression::ShuffleZstd => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                zstd::stream::encode_all(Cursor::new(bytes), 3)?
            }
            #[cfg(target_arch = "wasm32")]
            {
                bail!("Zstd encoding is native-only; browser API is decode-only")
            }
        }
    })
}
pub(crate) fn decompress(
    bytes: &[u8],
    codec: Compression,
    expected: usize,
    limits: &Limits,
) -> Result<Vec<u8>> {
    ensure!(
        expected <= limits.max_proto_bytes,
        "decompressed payload size limit exceeded"
    );
    if codec == Compression::None {
        ensure!(
            bytes.len() == expected,
            "uncompressed frame length mismatch"
        );
        return Ok(bytes.to_vec());
    }
    let mut source: Box<dyn Read + '_> = match codec {
        Compression::Gzip => Box::new(flate2::read::MultiGzDecoder::new(bytes)),
        Compression::Brotli => Box::new(brotli::Decompressor::new(bytes, 4096)),
        Compression::AutoZstd => bail!("auto-zstd is not a frame codec"),
        Compression::Zstd | Compression::ShuffleZstd => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut d = zstd::stream::read::Decoder::new(bytes)?;
                d.window_log_max(27)?;
                Box::new(d)
            }
            #[cfg(target_arch = "wasm32")]
            {
                crate::transport::check_zstd_window(bytes, limits)?;
                Box::new(
                    ruzstd::decoding::StreamingDecoder::new(bytes)
                        .map_err(|e| anyhow::anyhow!("Zstd header: {e}"))?,
                )
            }
        }
        Compression::None => unreachable!(),
    };
    let mut out = Vec::new();
    source
        .by_ref()
        .take(expected as u64 + 1)
        .read_to_end(&mut out)?;
    ensure!(
        out.len() == expected,
        "decompressed size differs from declared length"
    );
    let mut extra = [0];
    ensure!(source.read(&mut extra)? == 0, "extra decompressed bytes");
    if codec == Compression::ShuffleZstd {
        wire::shuffle_coordinates(&mut out, limits, true)?;
    }
    Ok(out)
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

pub struct Writer<W: Write> {
    output: W,
    metadata: proto::DatasetMetadata,
    options: EncodeOptions,
    index: proto::ChunkIndex,
    position: u64,
    rows: Vec<u64>,
}
impl<W: Write> Writer<W> {
    pub fn new(
        mut output: W,
        metadata: proto::DatasetMetadata,
        options: EncodeOptions,
    ) -> Result<Self> {
        codec::validate_metadata(&metadata, &options.limits)?;
        ensure!(
            options.chunk_features > 0 && options.chunk_coordinates > 0,
            "chunk limits must be positive"
        );
        let bytes = encode_message(&metadata, MessageKind::Metadata, &options.limits)?;
        let mut header = [0u8; 16];
        header[..4].copy_from_slice(b"TOPB");
        header[4] = 0;
        header[5] = 2;
        header[6..8].copy_from_slice(&1u16.to_le_bytes());
        header[8..12].copy_from_slice(&u32::try_from(bytes.len())?.to_le_bytes());
        header[12..16].copy_from_slice(&crc32c::crc32c(&bytes).to_le_bytes());
        output.write_all(&header)?;
        output.write_all(&bytes)?;
        let rows = vec![0; metadata.layers.len()];
        Ok(Self {
            output,
            metadata,
            options,
            index: proto::ChunkIndex::default(),
            position: HEADER_SIZE + bytes.len() as u64,
            rows,
        })
    }
    pub fn metadata(&self) -> &proto::DatasetMetadata {
        &self.metadata
    }
    pub fn write_chunk(&mut self, inputs: &[ChunkInput<'_>]) -> Result<()> {
        ensure!(
            self.index.entries.len() < self.options.limits.max_chunks,
            "chunk count limit exceeded"
        );
        let mut total = 0usize;
        for input in inputs {
            ensure!(
                self.rows.get(input.layer_id as usize) == Some(&input.row_start),
                "chunk rows must continue the layer's previous row range"
            );
            total = total
                .checked_add(input.features.len())
                .context("feature count overflow")?;
        }
        ensure!(total > 0, "empty chunk frames are not emitted");
        let chunk = codec::encode_chunk(
            self.index.entries.len().try_into()?,
            inputs,
            &self.metadata,
            &self.options.limits,
        )?;
        codec::decode_chunk(&chunk, &self.metadata, &self.options.limits)?;
        let mut raw = encode_message(&chunk, MessageKind::Chunk, &self.options.limits)?;
        let checksum = crc32c::crc32c(&raw);
        let (codec, payload) = match self.options.compression {
            mode @ (Compression::AutoZstd | Compression::ShuffleZstd) => {
                // Repeated coordinate words can compress better before shuffling.
                let plain = (mode == Compression::AutoZstd)
                    .then(|| compress(&raw, Compression::Zstd))
                    .transpose()?;
                wire::shuffle_coordinates(&mut raw, &self.options.limits, false)?;
                let shuffled = compress(&raw, Compression::ShuffleZstd)?;
                match plain {
                    Some(bytes) if bytes.len() <= shuffled.len() => (Compression::Zstd, bytes),
                    _ => (Compression::ShuffleZstd, shuffled),
                }
            }
            mode => (mode, compress(&raw, mode)?),
        };
        let mut header = [0u8; 32];
        header[..4].copy_from_slice(b"TCHK");
        header[4] = codec as u8;
        header[5] = 1;
        header[8..16].copy_from_slice(&(raw.len() as u64).to_le_bytes());
        header[16..24].copy_from_slice(&(payload.len() as u64).to_le_bytes());
        header[24..28].copy_from_slice(&checksum.to_le_bytes());
        self.output.write_all(&header)?;
        self.output.write_all(&payload)?;
        let length = FRAME_SIZE
            .checked_add(payload.len() as u64)
            .context("frame length overflow")?;
        self.index.entries.push(proto::ChunkIndexEntry {
            chunk_id: chunk.id,
            offset: self.position,
            length,
            bbox: chunk.bbox,
            feature_count: total.try_into()?,
        });
        self.position = self
            .position
            .checked_add(length)
            .context("file offset overflow")?;
        for input in inputs {
            self.rows[input.layer_id as usize] += input.features.len() as u64;
        }
        Ok(())
    }
    /// Split only resource-limit failures; preserve all rows and their order.
    pub fn write_batch(&mut self, inputs: &[ChunkInput<'_>]) -> Result<()> {
        match self.write_chunk(inputs) {
            Ok(()) => Ok(()),
            Err(error) => {
                let total = inputs.iter().try_fold(0usize, |n, i| {
                    n.checked_add(i.features.len())
                        .context("batch count overflow")
                })?;
                if !crate::budget::exceeded(&error) || total <= 1 {
                    return Err(error);
                }
                let mut remaining = total / 2;
                let mut left = Vec::new();
                let mut right = Vec::new();
                for input in inputs {
                    let take = remaining.min(input.features.len());
                    remaining -= take;
                    if take > 0 {
                        left.push(ChunkInput {
                            layer_id: input.layer_id,
                            row_start: input.row_start,
                            features: &input.features[..take],
                        });
                    }
                    if take < input.features.len() {
                        right.push(ChunkInput {
                            layer_id: input.layer_id,
                            row_start: input.row_start + take as u64,
                            features: &input.features[take..],
                        });
                    }
                }
                self.write_batch(&left)?;
                self.write_batch(&right)
            }
        }
    }
    pub fn finish(mut self) -> Result<W> {
        ensure!(
            self.rows
                .iter()
                .zip(&self.metadata.layers)
                .all(|(n, s)| *n == s.feature_count),
            "written row counts do not match metadata"
        );
        let index = encode_message(&self.index, MessageKind::Index, &self.options.limits)?;
        self.output.write_all(&index)?;
        let mut footer = [0u8; 24];
        footer[..4].copy_from_slice(b"TEND");
        footer[4..12].copy_from_slice(&self.position.to_le_bytes());
        footer[12..20].copy_from_slice(&(index.len() as u64).to_le_bytes());
        footer[20..24].copy_from_slice(&crc32c::crc32c(&index).to_le_bytes());
        self.output.write_all(&footer)?;
        self.output.flush()?;
        Ok(self.output)
    }
}

pub fn write_dataset<W: Write>(output: W, dataset: &Dataset, options: &EncodeOptions) -> Result<W> {
    ensure!(
        options.chunk_features > 0 && options.chunk_coordinates > 0,
        "chunk limits must be positive"
    );
    let mut writer = Writer::new(output, codec::metadata(dataset, options)?, options.clone())?;
    if options.partition != crate::Partition::Sequential {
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
    let mut rows = vec![0; writer.metadata.layers.len()];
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
                || (options.partition != crate::Partition::Spatial && !groups.contains_key(&id)))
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
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Dataset> {
    ensure!(
        bytes.len() <= limits.max_input_bytes,
        "in-memory input limit exceeded; use Reader"
    );
    Reader::open(Cursor::new(bytes), limits.clone())?.read_all()
}

pub struct Reader<R: Read + Seek> {
    source: R,
    metadata: proto::DatasetMetadata,
    index: proto::ChunkIndex,
    limits: Limits,
    file_len: u64,
    tree: std::sync::OnceLock<crate::spatial::PackedTree>,
}
impl<R: Read + Seek> Reader<R> {
    pub fn open(mut source: R, limits: Limits) -> Result<Self> {
        let file_len = source.seek(SeekFrom::End(0))?;
        ensure!(
            file_len >= HEADER_SIZE + FOOTER_SIZE,
            "truncated TopoBuf file"
        );
        source.seek(SeekFrom::Start(0))?;
        let mut h = [0u8; 16];
        source.read_exact(&mut h)?;
        ensure!(&h[..4] == b"TOPB", "invalid TOPB magic");
        ensure!(
            h[4] == 0 && h[5] == 2,
            "unsupported TopoBuf version {}.{}; 0.2 requires lossless coordinates; re-export legacy 0.1 files from the original source",
            h[4],
            h[5]
        );
        ensure!(h[6..8] == 1u16.to_le_bytes(), "unsupported file flags");
        let metadata_len = u32_at(&h, 8) as usize;
        ensure!(
            metadata_len <= limits.max_proto_bytes,
            "metadata length exceeds budget"
        );
        let metadata_end = HEADER_SIZE + metadata_len as u64;
        ensure!(
            metadata_end <= file_len - FOOTER_SIZE,
            "metadata exceeds file bounds"
        );
        let mut bytes = vec![0; metadata_len];
        source.read_exact(&mut bytes)?;
        ensure!(
            crc32c::crc32c(&bytes) == u32_at(&h, 12),
            "metadata CRC32C mismatch"
        );
        wire::preflight(&bytes, MessageKind::Metadata, &limits)?;
        let metadata = proto::DatasetMetadata::decode(bytes.as_slice())?;
        codec::validate_metadata(&metadata, &limits)?;
        source.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;
        let mut f = [0u8; 24];
        source.read_exact(&mut f)?;
        ensure!(&f[..4] == b"TEND", "invalid footer magic");
        let index_offset = u64_at(&f, 4);
        let index_length = u64_at(&f, 12);
        ensure!(
            index_offset >= metadata_end
                && index_offset.checked_add(index_length) == Some(file_len - FOOTER_SIZE),
            "invalid index range"
        );
        ensure!(
            index_length <= limits.max_proto_bytes as u64,
            "index length exceeds budget"
        );
        source.seek(SeekFrom::Start(index_offset))?;
        let mut bytes = vec![0; index_length as usize];
        source.read_exact(&mut bytes)?;
        ensure!(
            crc32c::crc32c(&bytes) == u32_at(&f, 20),
            "index CRC32C mismatch"
        );
        wire::preflight(&bytes, MessageKind::Index, &limits)?;
        let index = proto::ChunkIndex::decode(bytes.as_slice())?;
        ensure!(
            index.entries.len() <= limits.max_chunks,
            "chunk index count limit exceeded"
        );
        let mut cursor = metadata_end;
        let mut ids = BTreeSet::new();
        for entry in &index.entries {
            ensure!(ids.insert(entry.chunk_id), "duplicate chunk ID in index");
            ensure!(
                entry.offset == cursor && entry.length >= FRAME_SIZE,
                "overlapping, gapped, or undersized chunk range"
            );
            cursor = cursor
                .checked_add(entry.length)
                .context("chunk offset overflow")?;
            ensure!(cursor <= index_offset, "chunk overlaps index/footer");
            if let Some(b) = &entry.bbox {
                coordinates::validate_bounds(b, metadata.dimensions)?;
            }
            ensure!(
                coordinates::contains(&metadata.bbox, &entry.bbox),
                "index bbox exceeds dataset bbox"
            );
        }
        ensure!(cursor == index_offset, "unindexed bytes before chunk index");
        Ok(Self {
            source,
            metadata,
            index,
            limits,
            file_len,
            tree: Default::default(),
        })
    }
    pub fn metadata(&self) -> &proto::DatasetMetadata {
        &self.metadata
    }
    pub fn index(&self) -> &proto::ChunkIndex {
        &self.index
    }
    pub fn file_len(&self) -> u64 {
        self.file_len
    }
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    pub fn read_chunk_proto(&mut self, index: usize) -> Result<proto::Chunk> {
        let entry = self
            .index
            .entries
            .get(index)
            .context("chunk index out of range")?
            .clone();
        self.source.seek(SeekFrom::Start(entry.offset))?;
        let mut h = [0u8; 32];
        self.source.read_exact(&mut h)?;
        ensure!(&h[..4] == b"TCHK", "invalid chunk frame magic");
        ensure!(
            h[5] == 1 && h[6..8] == [0, 0] && h[28..32] == [0, 0, 0, 0],
            "unsupported chunk flags/reserved fields"
        );
        let codec = Compression::try_from(h[4])?;
        let raw_len = u64_at(&h, 8);
        let compressed_len = u64_at(&h, 16);
        ensure!(
            compressed_len.checked_add(FRAME_SIZE) == Some(entry.length),
            "frame/index length mismatch"
        );
        ensure!(
            raw_len <= self.limits.max_proto_bytes as u64,
            "uncompressed chunk exceeds budget"
        );
        ensure!(
            compressed_len <= self.limits.max_proto_bytes as u64 * 2 + 1024,
            "compressed chunk exceeds budget"
        );
        let mut payload = vec![0; usize::try_from(compressed_len)?];
        self.source.read_exact(&mut payload)?;
        let raw = decompress(&payload, codec, raw_len as usize, &self.limits)?;
        ensure!(
            crc32c::crc32c(&raw) == u32_at(&h, 24),
            "chunk CRC32C mismatch"
        );
        wire::preflight(&raw, MessageKind::Chunk, &self.limits)?;
        let chunk = proto::Chunk::decode(raw.as_slice())?;
        ensure!(
            chunk.id == entry.chunk_id && chunk.bbox == entry.bbox,
            "chunk/index ID or bbox mismatch"
        );
        let n = chunk.layers.iter().try_fold(0u64, |n, l| {
            n.checked_add(u64::from(l.feature_count))
                .context("chunk count overflow")
        })?;
        ensure!(
            n == u64::from(entry.feature_count),
            "chunk/index feature count mismatch"
        );
        // This method returns protobuf buffers. Call decode_chunk for structural
        // geometry validation before trusting offsets or references.
        Ok(chunk)
    }
    pub fn read_chunk(&mut self, index: usize) -> Result<DecodedChunk> {
        let chunk = self.read_chunk_proto(index)?;
        codec::decode_chunk(&chunk, &self.metadata, &self.limits)
    }
    /// Decode only selected layer rows. Shared arc buffers are still validated.
    pub fn read_chunk_layers(&mut self, index: usize, layer_ids: &[u32]) -> Result<DecodedChunk> {
        ensure!(
            layer_ids.windows(2).all(|v| v[0] < v[1])
                && layer_ids
                    .iter()
                    .all(|id| (*id as usize) < self.metadata.layers.len()),
            "layer selection must be sorted, unique and valid"
        );
        let mut chunk = self.read_chunk_proto(index)?;
        chunk
            .layers
            .retain(|l| layer_ids.binary_search(&l.layer_id).is_ok());
        codec::decode_chunk(&chunk, &self.metadata, &self.limits)
    }
    /// Retrieve one row without materializing the complete dataset.
    pub fn feature_at(&mut self, layer_id: u32, row: u64) -> Result<Feature> {
        let schema = self
            .metadata
            .layers
            .get(layer_id as usize)
            .context("invalid layer ID")?;
        ensure!(row < schema.feature_count, "feature index out of range");
        for index in 0..self.index.entries.len() {
            let mut chunk = self.read_chunk_proto(index)?;
            let start = chunk
                .layers
                .iter()
                .find(|l| {
                    l.layer_id == layer_id
                        && row >= l.row_start
                        && row - l.row_start < u64::from(l.feature_count)
                })
                .map(|l| l.row_start);
            if let Some(start) = start {
                chunk.layers.retain(|l| l.layer_id == layer_id);
                let decoded = codec::decode_chunk(&chunk, &self.metadata, &self.limits)?;
                return decoded
                    .layers
                    .into_iter()
                    .next()
                    .context("missing selected layer")?
                    .features
                    .into_iter()
                    .nth(usize::try_from(row - start)?)
                    .context("missing selected row");
            }
        }
        bail!("selected row is absent from chunk ranges")
    }
    /// Incremental consumption; callback errors cancel processing immediately.
    pub fn for_each_feature(
        &mut self,
        indexes: &[usize],
        layer_ids: &[u32],
        mut consume: impl FnMut(&proto::LayerSchema, Feature) -> Result<()>,
    ) -> Result<u64> {
        ensure!(
            indexes.windows(2).all(|v| v[0] < v[1]),
            "chunk selection must be sorted and unique"
        );
        ensure!(
            layer_ids.windows(2).all(|v| v[0] < v[1])
                && layer_ids
                    .iter()
                    .all(|id| (*id as usize) < self.metadata.layers.len()),
            "invalid layer selection"
        );
        let complete = indexes.len() == self.index.entries.len()
            && indexes.iter().copied().eq(0..self.index.entries.len());
        let mut rows = vec![0u64; self.metadata.layers.len()];
        let mut total = 0u64;
        for &index in indexes {
            let chunk = self.read_chunk_layers(index, layer_ids)?;
            for layer in chunk.layers {
                let row = &mut rows[layer.layer_id as usize];
                ensure!(
                    if complete {
                        *row == layer.row_start
                    } else {
                        *row <= layer.row_start
                    },
                    "invalid layer row sequence"
                );
                *row = layer
                    .row_start
                    .checked_add(layer.features.len() as u64)
                    .context("row overflow")?;
                for feature in layer.features {
                    consume(&self.metadata.layers[layer.layer_id as usize], feature)?;
                    total = total.checked_add(1).context("feature count overflow")?;
                }
            }
        }
        if complete {
            for &id in layer_ids {
                ensure!(
                    rows[id as usize] == self.metadata.layers[id as usize].feature_count,
                    "incomplete layer rows"
                );
            }
        }
        Ok(total)
    }
    pub fn query_bbox(&self, bbox: [f64; 4]) -> Result<Vec<usize>> {
        ensure!(
            bbox.iter().all(|v| v.is_finite()) && bbox[0] <= bbox[2] && bbox[1] <= bbox[3],
            "invalid query bbox"
        );
        let entries = &self.index.entries;
        Ok(self
            .tree
            .get_or_init(|| crate::spatial::PackedTree::build(entries))
            .query(entries, bbox))
    }
    /// Empty dataset context for streaming consumers, preserving schema and CRS.
    pub fn dataset_skeleton(&self) -> Result<Dataset> {
        let mut ds = Dataset {
            name: self.metadata.name.clone(),
            dimensions: self.metadata.dimensions,
            metadata: self.metadata.metadata.clone(),
            schemas: self
                .metadata
                .layers
                .iter()
                .map(|s| (s.name.clone(), crate::LayerDefinition::from(s)))
                .collect(),
            layers: self
                .metadata
                .layers
                .iter()
                .map(|s| Layer {
                    name: s.name.clone(),
                    geometry_type: s.geometry_type,
                    features: vec![],
                })
                .collect(),
            ..Default::default()
        };
        ds.set_reference(crate::SpatialReference::from_proto(
            self.metadata.crs.as_ref(),
        )?)?;
        Ok(ds)
    }
    pub fn read_all(&mut self) -> Result<Dataset> {
        self.collect(&(0..self.index.entries.len()).collect::<Vec<_>>(), true)
    }
    /// Chunk-level spatial filtering: returns entire intersecting chunks, not clipped features.
    pub fn read_selected(&mut self, indexes: &[usize]) -> Result<Dataset> {
        self.collect(indexes, false)
    }
    fn collect(&mut self, indexes: &[usize], complete: bool) -> Result<Dataset> {
        ensure!(
            indexes.windows(2).all(|v| v[0] < v[1]),
            "selected chunk indexes must be sorted and unique"
        );
        let mut ds = self.dataset_skeleton()?;
        let mut total = 0usize;
        let mut coordinates = 0usize;
        let mut estimated = 0usize;
        for index in indexes {
            let chunk = self.read_chunk(*index)?;
            for layer in chunk.layers {
                let target = &mut ds.layers[layer.layer_id as usize];
                if complete {
                    ensure!(
                        layer.row_start == target.features.len() as u64,
                        "layer row ranges are missing, reordered, or overlapping"
                    );
                }
                total = total
                    .checked_add(layer.features.len())
                    .context("feature count overflow")?;
                ensure!(
                    total <= self.limits.max_features,
                    "full-dataset feature budget exceeded; iterate read_chunk instead"
                );
                for f in &layer.features {
                    let strings = f.properties.iter().try_fold(0usize, |n, (k, v)| {
                        n.checked_add(k.len())
                            .and_then(|n| n.checked_add(v.as_str().map_or(0, str::len)))
                            .context("string size overflow")
                    })?;
                    let id_bytes = match &f.id {
                        Some(FeatureId::String(s)) => s.len(),
                        _ => 0,
                    };
                    estimated = estimated
                        .checked_add(strings)
                        .and_then(|n| n.checked_add(id_bytes))
                        .context("memory estimate overflow")?;

                    let n = f.geometry.as_ref().map_or(0, Geometry::coordinate_count);
                    coordinates = coordinates
                        .checked_add(n)
                        .context("coordinate count overflow")?;
                    estimated = estimated
                        .checked_add(
                            n.checked_mul(48).context("memory estimate overflow")?
                                + f.properties.len() * 128
                                + 256,
                        )
                        .context("memory estimate overflow")?;
                }
                ensure!(
                    coordinates <= self.limits.max_expanded_coordinates
                        && estimated <= self.limits.max_decoded_bytes,
                    "full-dataset memory budget exceeded; iterate read_chunk instead"
                );
                target.features.extend(layer.features);
            }
        }
        if complete {
            ensure!(
                ds.layers
                    .iter()
                    .zip(&self.metadata.layers)
                    .all(|(l, s)| l.features.len() as u64 == s.feature_count),
                "dataset row counts differ from metadata"
            );
        }
        Ok(ds)
    }
}

#[derive(Debug, serde::Serialize)]
pub struct ValidationReport {
    pub chunks: usize,
    pub features: u64,
    pub arcs: u64,
    pub stored_coordinates: u64,
}
impl<R: Read + Seek> Reader<R> {
    /// Full structural validation, retaining only one decoded chunk at a time.
    pub fn validate(&mut self) -> Result<ValidationReport> {
        let mut rows = vec![0u64; self.metadata.layers.len()];
        let mut report = ValidationReport {
            chunks: self.index.entries.len(),
            features: 0,
            arcs: 0,
            stored_coordinates: 0,
        };
        for i in 0..self.index.entries.len() {
            let chunk = self.read_chunk(i)?;
            report.arcs = report
                .arcs
                .checked_add(chunk.arc_count as u64)
                .context("arc total overflow")?;
            report.stored_coordinates = report
                .stored_coordinates
                .checked_add(chunk.stored_coordinates as u64)
                .context("coordinate total overflow")?;
            for layer in chunk.layers {
                let count = &mut rows[layer.layer_id as usize];
                ensure!(
                    *count == layer.row_start,
                    "layer row ranges are missing, reordered, or overlapping"
                );
                *count = count
                    .checked_add(layer.features.len() as u64)
                    .context("row total overflow")?;
                report.features = report
                    .features
                    .checked_add(layer.features.len() as u64)
                    .context("feature total overflow")?;
            }
        }
        ensure!(
            rows.iter()
                .zip(&self.metadata.layers)
                .all(|(n, s)| *n == s.feature_count),
            "dataset feature count differs from metadata"
        );
        Ok(report)
    }
}
