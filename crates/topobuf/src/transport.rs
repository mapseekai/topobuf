//! Bounded, host-independent framing for browser and range-based readers.

use crate::{
    Compression, Error, Result, codec, columnar,
    container::{FRAME_SIZE, MAX_COMPRESSED_OVERHEAD, MAX_FRAME_OVERHEAD, u32_at, u64_at},
    coordinates,
    error::{ResultExt, ensure},
    model::{Dimensions, Limits},
    proto,
    wire::{self, MessageKind},
};
use prost::Message;
use std::collections::BTreeSet;

/// Parses the metadata byte length from the 16-byte `TOPB` file header.
///
/// # Errors
///
/// Returns an error if the header size, magic, version, flags, or metadata budget is invalid.
pub fn metadata_length(header: &[u8], limits: &Limits) -> Result<usize> {
    ensure!(header.len() == 16, "header must contain 16 bytes");
    if &header[..4] != b"TOPB" || header[4..6] != [0, 2] {
        return Err(Error::format("unsupported TopoBuf header/version"));
    }
    if header[6..8] != [1, 0] {
        return Err(Error::format("unsupported header flags"));
    }
    let n = u32_at(header, 8)? as usize;
    crate::budget::require(n <= limits.max_proto_bytes, "metadata byte budget exceeded")?;
    Ok(n)
}

/// Verified byte range of the chunk index recorded in the `TEND` footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Footer {
    /// Byte offset of the chunk index from the start of the file.
    pub index_offset: u64,
    /// Byte length of the serialized chunk index.
    pub index_length: u64,
}

/// Parses and range-checks the 24-byte `TEND` footer.
///
/// # Errors
///
/// Returns an error if the footer magic, length, budget, or range is invalid.
pub fn footer(bytes: &[u8], file_size: u64, limits: &Limits) -> Result<Footer> {
    ensure!(bytes.len() == 24 && file_size >= 40, "invalid footer size");
    if &bytes[..4] != b"TEND" {
        return Err(Error::format("invalid footer magic"));
    }
    let f = Footer {
        index_offset: u64_at(bytes, 4)?,
        index_length: u64_at(bytes, 12)?,
    };
    crate::budget::require(
        f.index_length <= limits.max_proto_bytes as u64,
        "index byte budget exceeded",
    )?;
    if f.index_offset < 16 || f.index_offset.checked_add(f.index_length) != Some(file_size - 24) {
        return Err(Error::format("invalid index range"));
    }
    Ok(f)
}

/// Verifies header, metadata, footer, and chunk index slices fetched via range requests.
///
/// # Errors
///
/// Returns an error if framing, CRC32C checksums, protobuf preflight, bounds, or counts fail.
pub fn catalog(
    prefix: &[u8],
    tail: &[u8],
    index_bytes: &[u8],
    file_size: u64,
    limits: &Limits,
) -> Result<(proto::DatasetMetadata, proto::ChunkIndex)> {
    ensure!(prefix.len() >= 16, "truncated metadata header");
    let n = metadata_length(&prefix[..16], limits)?;
    if prefix.len() != n + 16 {
        return Err(Error::format("metadata length mismatch"));
    }
    let f = footer(tail, file_size, limits)?;
    if f.index_offset < prefix.len() as u64 || index_bytes.len() as u64 != f.index_length {
        return Err(Error::format("index/catalog range mismatch"));
    }
    if crc32c::crc32c(&prefix[16..]) != u32_at(prefix, 12)? {
        return Err(Error::format("metadata CRC32C mismatch"));
    }
    if crc32c::crc32c(index_bytes) != u32_at(tail, 20)? {
        return Err(Error::format("index CRC32C mismatch"));
    }
    wire::preflight(&prefix[16..], MessageKind::Metadata, limits)?;
    wire::preflight(index_bytes, MessageKind::Index, limits)?;
    let m = proto::DatasetMetadata::decode(&prefix[16..])?;
    codec::validate_metadata(&m, limits)?;
    let dimensions = Dimensions::try_from(m.dimensions)?;
    let index = proto::ChunkIndex::decode(index_bytes)?;
    crate::budget::require(
        index.entries.len() <= limits.max_chunks,
        "chunk count budget exceeded",
    )?;
    let mut ids = BTreeSet::new();
    let mut offset = prefix.len() as u64;
    let mut total = 0u64;
    for e in &index.entries {
        if !ids.insert(e.chunk_id) {
            return Err(Error::format("duplicate chunk ID"));
        }
        if e.offset != offset || e.length < FRAME_SIZE {
            return Err(Error::format("gapped/overlapping index"));
        }
        crate::budget::require(
            e.length <= (limits.max_proto_bytes as u64).saturating_mul(2) + MAX_FRAME_OVERHEAD,
            "frame byte budget exceeded",
        )?;
        offset = offset.checked_add(e.length).context("index overflow")?;
        if offset > f.index_offset {
            return Err(Error::format("chunk overlaps index"));
        }
        if let Some(b) = &e.bbox {
            coordinates::validate_bounds(b, dimensions)?;
        }
        if !coordinates::contains(m.bbox.as_ref(), e.bbox.as_ref()) {
            return Err(Error::format("index bbox outside dataset"));
        }
        total = total
            .checked_add(u64::from(e.feature_count))
            .context("row count overflow")?;
    }
    let declared = m.layers.iter().try_fold(0u64, |n, l| {
        n.checked_add(l.feature_count)
            .context("schema row overflow")
    })?;
    if total != declared || offset != f.index_offset {
        return Err(Error::format("index totals/range mismatch"));
    }
    Ok((m, index))
}

/// Verifies, decompresses, and structurally validates a single fetched chunk frame.
///
/// # Errors
///
/// Returns an error if frame sizing, magic, flags, checksum, codec, or columnar checks fail.
pub fn chunk(
    frame: &[u8],
    entry: &proto::ChunkIndexEntry,
    metadata: &proto::DatasetMetadata,
    limits: &Limits,
) -> Result<proto::Chunk> {
    if frame.len() < FRAME_SIZE as usize || frame.len() as u64 != entry.length {
        return Err(Error::format("frame/index size mismatch"));
    }
    if &frame[..4] != b"TCHK" {
        return Err(Error::format("invalid chunk magic"));
    }
    if frame[5..8] != [1, 0, 0] || frame[28..32] != [0, 0, 0, 0] {
        return Err(Error::format("unsupported frame flags"));
    }
    let raw = u64_at(frame, 8)?;
    let stored = u64_at(frame, 16)?;
    crate::budget::require(
        raw <= limits.max_proto_bytes as u64
            && stored <= (limits.max_proto_bytes as u64) * 2 + MAX_COMPRESSED_OVERHEAD,
        "chunk byte budget exceeded",
    )?;
    if stored.checked_add(FRAME_SIZE) != Some(frame.len() as u64) {
        return Err(Error::format("stored size mismatch"));
    }
    let bytes = crate::container::decompress(
        &frame[32..],
        Compression::try_from(frame[4])?,
        usize::try_from(raw)?,
        limits,
    )?;
    if crc32c::crc32c(&bytes) != u32_at(frame, 24)? {
        return Err(Error::format("chunk CRC32C mismatch"));
    }
    wire::preflight(&bytes, MessageKind::Chunk, limits)?;
    let c = proto::Chunk::decode(bytes.as_slice())?;
    if c.id != entry.chunk_id || c.bbox != entry.bbox {
        return Err(Error::format("chunk/index ID or bbox mismatch"));
    }
    let count = c.layers.iter().try_fold(0u64, |n, l| {
        n.checked_add(u64::from(l.feature_count))
            .context("row count overflow")
    })?;
    if count != u64::from(entry.feature_count) {
        return Err(Error::format("chunk/index count mismatch"));
    }
    columnar::validate(&c, metadata, limits)?;
    Ok(c)
}

/// Inspects the Zstd frame window before the pure-Rust decoder can allocate it.
#[cfg(target_arch = "wasm32")]
pub(crate) fn check_zstd_window(b: &[u8], limits: &Limits) -> Result<()> {
    ensure!(
        b.len() >= 5 && b[..4] == [0x28, 0xb5, 0x2f, 0xfd],
        "unsupported Zstd frame"
    );
    let descriptor = b[4];
    ensure!(descriptor & 0x18 == 0, "reserved Zstd descriptor bits");
    let single = descriptor & 0x20 != 0;
    let mut pos = 5usize;
    let mut window = 0u64;
    if !single {
        let w = *b.get(pos).context("truncated Zstd window")?;
        pos += 1;
        let base = 1u64 << (10 + (w >> 3));
        window = base + (base / 8) * u64::from(w & 7);
    }
    let dict_len = [0, 1, 2, 4][(descriptor & 3) as usize];
    let dict = b
        .get(pos..pos + dict_len)
        .context("truncated dictionary ID")?;
    ensure!(
        dict.iter().all(|b| *b == 0),
        "external Zstd dictionaries are unsupported"
    );
    pos += dict_len;
    let size_len = match descriptor >> 6 {
        0 => usize::from(single),
        1 => 2,
        2 => 4,
        _ => 8,
    };
    let size = b
        .get(pos..pos + size_len)
        .context("truncated Zstd content size")?;
    if single {
        let mut word = [0; 8];
        word[..size_len].copy_from_slice(size);
        window = u64::from_le_bytes(word);
        if size_len == 2 {
            window += 256;
        }
    }
    ensure!(
        window <= (limits.max_decoded_bytes as u64 / 2).min(128 * 1024 * 1024),
        "Zstd window budget exceeded"
    );
    Ok(())
}
