//! Allocation preflight for known protobuf message trees before prost decoding.

use crate::{
    Limits, Result,
    error::{ResultExt, bail, ensure},
};

#[derive(Debug, Clone, Copy)]
pub(crate) enum MessageKind {
    Metadata,
    Crs,
    Bbox,
    Schema,
    PropertySchema,
    Strings,
    Arcs,
    Layer,
    Ids,
    Property,
    Geometry,
    PointArray,
    Chunk,
    Index,
    Entry,
    Map,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShuffleDirection {
    Forward,
    Inverse,
}

fn child(kind: MessageKind, field: u64) -> Option<MessageKind> {
    match (kind, field) {
        (MessageKind::Metadata, 4) => Some(MessageKind::Crs),
        (MessageKind::Metadata, 5) | (MessageKind::Chunk, 2) | (MessageKind::Entry, 4) => {
            Some(MessageKind::Bbox)
        }
        (MessageKind::Metadata, 6) => Some(MessageKind::Map),
        (MessageKind::Metadata, 7) => Some(MessageKind::Schema),
        (MessageKind::Schema, 6) => Some(MessageKind::PropertySchema),
        (MessageKind::Chunk, 3) => Some(MessageKind::Strings),
        (MessageKind::Chunk, 4) => Some(MessageKind::Arcs),
        (MessageKind::Chunk, 5) => Some(MessageKind::Layer),
        (MessageKind::Layer, 4) => Some(MessageKind::Ids),
        (MessageKind::Layer, 10 | 11) => Some(MessageKind::PointArray),
        (MessageKind::Layer, 12..=15) => Some(MessageKind::Geometry),
        (MessageKind::Layer, 20) => Some(MessageKind::Property),
        (MessageKind::Layer, 21) => Some(MessageKind::Bbox),
        (MessageKind::Index, 1) => Some(MessageKind::Entry),
        _ => None,
    }
}

fn varint(bytes: &[u8], pos: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let b = *bytes.get(*pos).context("truncated protobuf varint")?;
        *pos += 1;
        ensure!(i != 9 || b <= 1, "protobuf varint overflow");
        v |= u64::from(b & 127) << (i * 7);
        if b & 128 == 0 {
            return Ok(v);
        }
    }
    bail!("overlong protobuf varint")
}

fn charge(total: &mut usize, n: usize, limits: &Limits) -> Result<()> {
    *total = total
        .checked_add(n)
        .context("allocation estimate overflow")?;
    crate::budget::require(
        *total <= limits.max_decoded_bytes,
        "protobuf decoded allocation budget exceeded",
    )?;
    Ok(())
}

fn scan(
    bytes: &[u8],
    kind: MessageKind,
    depth: usize,
    budget: &mut usize,
    limits: &Limits,
    base: usize,
    ranges: &mut Option<Vec<std::ops::Range<usize>>>,
) -> Result<()> {
    ensure!(depth <= limits.max_depth, "protobuf nesting limit exceeded");
    charge(budget, 512, limits)?;
    let mut pos = 0;
    while pos < bytes.len() {
        let tag = varint(bytes, &mut pos)?;
        ensure!(
            tag >> 3 != 0 && tag >> 3 <= 0x1fff_ffff,
            "invalid protobuf field number"
        );
        charge(budget, 64, limits)?;
        match tag & 7 {
            0 => {
                varint(bytes, &mut pos)?;
            }
            1 => {
                pos = pos.checked_add(8).context("wire offset overflow")?;
            }
            5 => {
                pos = pos.checked_add(4).context("wire offset overflow")?;
            }
            2 => {
                let len: usize = varint(bytes, &mut pos)?
                    .try_into()
                    .context("protobuf length exceeds address space")?;
                let end = pos.checked_add(len).context("protobuf length overflow")?;
                let payload = bytes.get(pos..end).context("truncated protobuf field")?;
                if let Some(next) = child(kind, tag >> 3) {
                    scan(payload, next, depth + 1, budget, limits, base + pos, ranges)?;
                } else {
                    charge(
                        budget,
                        len.checked_mul(16).context("wire allocation overflow")?,
                        limits,
                    )?;
                }
                if matches!(kind, MessageKind::Arcs | MessageKind::PointArray)
                    && tag >> 3 == 3
                    && let Some(ranges) = ranges
                {
                    ensure!(len.is_multiple_of(8), "misaligned packed coordinates");
                    if len >= 16 {
                        ranges.push(base + pos..base + end);
                    }
                }
                pos = end;
            }
            _ => bail!("protobuf groups/unknown wire types are not supported"),
        }
        ensure!(pos <= bytes.len(), "truncated fixed-width protobuf field");
    }
    Ok(())
}

pub(crate) fn preflight(bytes: &[u8], kind: MessageKind, limits: &Limits) -> Result<usize> {
    crate::budget::require(
        bytes.len() <= limits.max_proto_bytes,
        "protobuf payload size limit exceeded",
    )?;
    let mut budget = bytes.len();
    scan(bytes, kind, 0, &mut budget, limits, 0, &mut None)?;
    Ok(budget)
}

// Transpose only the bytes of packed coordinate words. Tags, offsets, properties
// and bounds stay in place. Fixed tiles bound scratch space even on wasm32.
pub(crate) fn shuffle_coordinates(
    bytes: &mut [u8],
    limits: &Limits,
    direction: ShuffleDirection,
) -> Result<()> {
    let mut ranges = Vec::new();
    let mut maybe_ranges = Some(Vec::new());
    let mut budget = bytes.len();
    scan(
        bytes,
        MessageKind::Chunk,
        0,
        &mut budget,
        limits,
        0,
        &mut maybe_ranges,
    )?;
    if let Some(found) = maybe_ranges {
        ranges = found;
    }
    let mut scratch = [0u8; 8192];
    for range in ranges {
        for tile in bytes[range].chunks_mut(scratch.len()) {
            let count = tile.len() / 8;
            scratch[..tile.len()].copy_from_slice(tile);
            for lane in 0..8 {
                for i in 0..count {
                    let a = 8 * i + lane;
                    let b = lane * count + i;
                    match direction {
                        ShuffleDirection::Inverse => tile[a] = scratch[b],
                        ShuffleDirection::Forward => tile[b] = scratch[a],
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto;
    use prost::Message;

    #[test]
    fn preflight_rejects_excessive_nesting_and_truncation() {
        let msg = proto::Chunk {
            bbox: Some(proto::BoundingBox {
                min: vec![0.0, 0.0],
                max: vec![1.0, 1.0],
            }),
            ..Default::default()
        };
        let bytes = msg.encode_to_vec();
        assert!(preflight(&bytes, MessageKind::Chunk, &Limits::default()).is_ok());
        assert!(
            preflight(
                &bytes[..bytes.len() - 1],
                MessageKind::Chunk,
                &Limits::default()
            )
            .is_err()
        );
        let shallow = Limits {
            max_depth: 0,
            ..Limits::default()
        };
        assert!(preflight(&bytes, MessageKind::Chunk, &shallow).is_err());
    }

    #[test]
    fn unknown_protobuf_fields_can_be_skipped() {
        let msg = proto::Chunk {
            bbox: Some(proto::BoundingBox {
                min: vec![0.0, 0.0],
                max: vec![1.0, 1.0],
            }),
            ..Default::default()
        };
        let mut bytes = msg.encode_to_vec();
        bytes.extend([0xa0, 0x06, 0x01]);
        assert!(preflight(&bytes, MessageKind::Chunk, &Limits::default()).is_ok());
        assert!(proto::Chunk::decode(bytes.as_slice()).is_ok());
    }
}
