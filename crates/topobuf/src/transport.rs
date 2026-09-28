//! Bounded, host-independent framing for browser and range-based readers.
use crate::{
    codec, columnar, coordinates, proto,
    wire::{self, MessageKind},
    Compression, Limits, Result,
};
use anyhow::{ensure, Context};
use prost::Message;
use std::collections::BTreeSet;

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

pub fn metadata_length(header: &[u8], limits: &Limits) -> Result<usize> {
    ensure!(header.len() == 16, "header must contain 16 bytes");
    ensure!(
        &header[..4] == b"TOPB" && header[4..6] == [0, 2],
        "unsupported TopoBuf header/version"
    );
    ensure!(header[6..8] == [1, 0], "unsupported header flags");
    let n = u32_at(header, 8) as usize;
    ensure!(n <= limits.max_proto_bytes, "metadata byte budget exceeded");
    Ok(n)
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Footer {
    pub index_offset: u64,
    pub index_length: u64,
}
pub fn footer(bytes: &[u8], file_size: u64, limits: &Limits) -> Result<Footer> {
    ensure!(bytes.len() == 24 && file_size >= 40, "invalid footer size");
    ensure!(&bytes[..4] == b"TEND", "invalid footer magic");
    let f = Footer {
        index_offset: u64_at(bytes, 4),
        index_length: u64_at(bytes, 12),
    };
    ensure!(
        f.index_length <= limits.max_proto_bytes as u64,
        "index byte budget exceeded"
    );
    ensure!(
        f.index_offset >= 16 && f.index_offset.checked_add(f.index_length) == Some(file_size - 24),
        "invalid index range"
    );
    Ok(f)
}

pub fn catalog(
    prefix: &[u8],
    tail: &[u8],
    index_bytes: &[u8],
    file_size: u64,
    limits: &Limits,
) -> Result<(proto::DatasetMetadata, proto::ChunkIndex)> {
    ensure!(prefix.len() >= 16, "truncated metadata header");
    let n = metadata_length(&prefix[..16], limits)?;
    ensure!(prefix.len() == n + 16, "metadata length mismatch");
    let f = footer(tail, file_size, limits)?;
    ensure!(
        f.index_offset >= prefix.len() as u64 && index_bytes.len() as u64 == f.index_length,
        "index/catalog range mismatch"
    );
    ensure!(
        crc32c::crc32c(&prefix[16..]) == u32_at(prefix, 12),
        "metadata CRC32C mismatch"
    );
    ensure!(
        crc32c::crc32c(index_bytes) == u32_at(tail, 20),
        "index CRC32C mismatch"
    );
    wire::preflight(&prefix[16..], MessageKind::Metadata, limits)?;
    wire::preflight(index_bytes, MessageKind::Index, limits)?;
    let m = proto::DatasetMetadata::decode(&prefix[16..])?;
    codec::validate_metadata(&m, limits)?;
    let index = proto::ChunkIndex::decode(index_bytes)?;
    ensure!(
        index.entries.len() <= limits.max_chunks,
        "chunk count budget exceeded"
    );
    let mut ids = BTreeSet::new();
    let mut offset = prefix.len() as u64;
    let mut total = 0u64;
    for e in &index.entries {
        ensure!(ids.insert(e.chunk_id), "duplicate chunk ID");
        ensure!(
            e.offset == offset && e.length >= 32,
            "gapped/overlapping index"
        );
        ensure!(
            e.length <= (limits.max_proto_bytes as u64).saturating_mul(2) + 1056,
            "frame byte budget exceeded"
        );
        offset = offset.checked_add(e.length).context("index overflow")?;
        ensure!(offset <= f.index_offset, "chunk overlaps index");
        if let Some(b) = &e.bbox {
            coordinates::validate_bounds(b, m.dimensions)?;
        }
        ensure!(
            coordinates::contains(&m.bbox, &e.bbox),
            "index bbox outside dataset"
        );
        total = total
            .checked_add(u64::from(e.feature_count))
            .context("row count overflow")?;
    }
    let declared = m.layers.iter().try_fold(0u64, |n, l| {
        n.checked_add(l.feature_count)
            .context("schema row overflow")
    })?;
    ensure!(
        total == declared && offset == f.index_offset,
        "index totals/range mismatch"
    );
    Ok((m, index))
}

pub fn chunk(
    frame: &[u8],
    entry: &proto::ChunkIndexEntry,
    metadata: &proto::DatasetMetadata,
    limits: &Limits,
) -> Result<proto::Chunk> {
    ensure!(
        frame.len() >= 32 && frame.len() as u64 == entry.length,
        "frame/index size mismatch"
    );
    ensure!(&frame[..4] == b"TCHK", "invalid chunk magic");
    ensure!(
        frame[5..8] == [1, 0, 0] && frame[28..32] == [0, 0, 0, 0],
        "unsupported frame flags"
    );
    let raw = u64_at(frame, 8);
    let stored = u64_at(frame, 16);
    ensure!(
        raw <= limits.max_proto_bytes as u64
            && stored <= (limits.max_proto_bytes as u64) * 2 + 1024,
        "chunk byte budget exceeded"
    );
    ensure!(
        stored.checked_add(32) == Some(frame.len() as u64),
        "stored size mismatch"
    );
    let bytes = crate::container::decompress(
        &frame[32..],
        Compression::try_from(frame[4])?,
        usize::try_from(raw)?,
        limits,
    )?;
    ensure!(
        crc32c::crc32c(&bytes) == u32_at(frame, 24),
        "chunk CRC32C mismatch"
    );
    wire::preflight(&bytes, MessageKind::Chunk, limits)?;
    let c = proto::Chunk::decode(bytes.as_slice())?;
    ensure!(
        c.id == entry.chunk_id && c.bbox == entry.bbox,
        "chunk/index ID or bbox mismatch"
    );
    let count = c.layers.iter().try_fold(0u64, |n, l| {
        n.checked_add(u64::from(l.feature_count))
            .context("row count overflow")
    })?;
    ensure!(
        count == u64::from(entry.feature_count),
        "chunk/index count mismatch"
    );
    columnar::validate(&c, metadata, limits)?;
    Ok(c)
}

/// Inspect the window before the pure-Rust Zstd decoder can allocate it.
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
