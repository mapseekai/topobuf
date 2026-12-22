//! Streaming TopoBuf container writer.

use super::{
    EncodeOptions, FRAME_SIZE, HEADER_SIZE,
    compression::{Compression, compress},
};
use crate::{
    Result,
    codec::{self, ChunkInput},
    error::{ResultExt, ensure},
    model::Limits,
    proto,
    wire::{self, MessageKind, ShuffleDirection},
};
use prost::Message;
use std::{fmt, io::Write};

fn encode_message<M: Message>(m: &M, kind: MessageKind, limits: &Limits) -> Result<Vec<u8>> {
    crate::budget::require(
        m.encoded_len() <= limits.max_proto_bytes,
        "protobuf encoded size limit exceeded; reduce chunk size",
    )?;
    let bytes = m.encode_to_vec();
    wire::preflight(&bytes, kind, limits)?;
    Ok(bytes)
}

/// Streaming writer that emits a `TOPB` header, compressed `TCHK` frames, index, and `TEND` footer.
pub struct Writer<W> {
    output: W,
    metadata: proto::DatasetMetadata,
    options: EncodeOptions,
    index: proto::ChunkIndex,
    position: u64,
    rows: Vec<u64>,
}

impl<W> fmt::Debug for Writer<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Writer")
            .field("position", &self.position)
            .field("chunks", &self.index.entries.len())
            .field("layers", &self.metadata.layers.len())
            .field("compression", &self.options.compression)
            .finish_non_exhaustive()
    }
}

impl<W: Write> Writer<W> {
    /// Validates `metadata` and `options`, writes the `TOPB` header, and returns a streaming writer.
    ///
    /// # Errors
    ///
    /// Returns an error if metadata validation fails, chunk limits are zero, or writing fails.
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

    /// Returns the validated dataset metadata written in the file header.
    #[must_use]
    pub fn metadata(&self) -> &proto::DatasetMetadata {
        &self.metadata
    }

    /// Encodes, self-checks, compresses, and writes a single chunk frame.
    ///
    /// # Errors
    ///
    /// Returns an error if row ranges are discontinuous, chunk limits or budgets are exceeded,
    /// or writing to the sink fails.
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
                wire::shuffle_coordinates(
                    &mut raw,
                    &self.options.limits,
                    ShuffleDirection::Forward,
                )?;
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

    /// Writes `inputs`, recursively splitting only resource-limit failures while preserving row order.
    ///
    /// # Errors
    ///
    /// Returns an error if a non-budget error occurs or a single-feature chunk still exceeds limits.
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

    /// Writes the chunk index and `TEND` footer, flushes `output`, and returns it.
    ///
    /// # Errors
    ///
    /// Returns an error if written row counts disagree with metadata or flushing fails.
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
