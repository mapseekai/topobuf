//! Allocation preflight for known protobuf message trees before prost decoding.
use crate::{Limits, Result};
use anyhow::{bail, ensure, Context};

#[derive(Clone, Copy)]
pub enum MessageKind {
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
    Chunk,
    Index,
    Entry,
    Map,
}
fn child(kind: MessageKind, field: u64) -> Option<MessageKind> {
    use MessageKind::*;
    match (kind, field) {
        (Metadata, 4) => Some(Crs),
        (Metadata, 5) => Some(Bbox),
        (Metadata, 6) => Some(Map),
        (Metadata, 7) => Some(Schema),
        (Schema, 6) => Some(PropertySchema),
        (Chunk, 2) => Some(Bbox),
        (Chunk, 3) => Some(Strings),
        (Chunk, 4) => Some(Arcs),
        (Chunk, 5) => Some(Layer),
        (Layer, 4) => Some(Ids),
        (Layer, 10..=15) => Some(Geometry),
        (Layer, 20) => Some(Property),
        (Layer, 21) => Some(Bbox),
        (Index, 1) => Some(Entry),
        (Entry, 4) => Some(Bbox),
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
                    scan(payload, next, depth + 1, budget, limits)?;
                } else {
                    charge(
                        budget,
                        len.checked_mul(16).context("wire allocation overflow")?,
                        limits,
                    )?;
                }
                pos = end;
            }
            _ => bail!("protobuf groups/unknown wire types are not supported"),
        }
        ensure!(pos <= bytes.len(), "truncated fixed-width protobuf field");
    }
    Ok(())
}

pub fn preflight(bytes: &[u8], kind: MessageKind, limits: &Limits) -> Result<usize> {
    crate::budget::require(
        bytes.len() <= limits.max_proto_bytes,
        "protobuf payload size limit exceeded",
    )?;
    let mut budget = bytes.len();
    scan(bytes, kind, 0, &mut budget, limits)?;
    Ok(budget)
}
