//! Lossless coordinates. No arithmetic is applied to stored coordinate words.
use crate::{model::*, proto, Result};
use anyhow::{ensure, Context};

#[derive(Debug, Clone)]
pub struct Float64Codec {
    pub dimensions: u32,
}
impl Float64Codec {
    pub fn new(dimensions: u32) -> Result<Self> {
        ensure!(matches!(dimensions, 2 | 3), "dimensions must be 2 or 3");
        Ok(Self { dimensions })
    }
    pub fn encode(&self, p: &Coord) -> Result<BitCoord> {
        let mut bits = [0; 3];
        for (d, value) in p.iter().enumerate().take(self.dimensions as usize) {
            ensure!(value.is_finite(), "non-finite coordinate");
            bits[d] = value.to_bits();
        }
        Ok(bits)
    }
    pub fn restore(&self, p: &BitCoord) -> Result<Coord> {
        let mut out = [0.0; 3];
        for (d, word) in p.iter().enumerate().take(self.dimensions as usize) {
            out[d] = f64::from_bits(*word);
            ensure!(out[d].is_finite(), "non-finite coordinate bit pattern");
        }
        Ok(out)
    }
    pub fn geometry(&self, g: &Geometry) -> Result<Geometry<BitCoord>> {
        // Retain every vertex, including consecutive duplicates and ring endpoints.
        g.try_map(&mut |p| self.encode(p))
    }
}

pub fn extend_bounds(b: &mut Option<proto::BoundingBox>, p: &BitCoord, dimensions: u32) {
    let p = p.map(f64::from_bits);
    let b = b.get_or_insert_with(|| proto::BoundingBox {
        min: p[..dimensions as usize].to_vec(),
        max: p[..dimensions as usize].to_vec(),
    });
    for (d, &value) in p.iter().enumerate().take(dimensions as usize) {
        b.min[d] = b.min[d].min(value);
        b.max[d] = b.max[d].max(value);
    }
}
pub fn union_bounds(b: &mut Option<proto::BoundingBox>, other: &Option<proto::BoundingBox>) {
    if let Some(other) = other {
        if let Some(b) = b {
            for d in 0..b.min.len() {
                b.min[d] = b.min[d].min(other.min[d]);
                b.max[d] = b.max[d].max(other.max[d]);
            }
        } else {
            *b = Some(other.clone());
        }
    }
}
pub fn validate_bounds(b: &proto::BoundingBox, dimensions: u32) -> Result<()> {
    ensure!(matches!(dimensions, 2 | 3), "invalid bbox dimensions");
    ensure!(
        b.min.len() == dimensions as usize && b.max.len() == dimensions as usize,
        "bbox dimension mismatch"
    );
    ensure!(
        b.min
            .iter()
            .zip(&b.max)
            .all(|(a, b)| a.is_finite() && b.is_finite() && a <= b),
        "invalid bbox bounds"
    );
    Ok(())
}
pub fn contains(outer: &Option<proto::BoundingBox>, inner: &Option<proto::BoundingBox>) -> bool {
    match (outer, inner) {
        (_, None) => true,
        (None, Some(_)) => false,
        (Some(a), Some(b)) => {
            a.min.len() == b.min.len()
                && a.max.len() == a.min.len()
                && b.max.len() == b.min.len()
                && (0..a.min.len()).all(|d| a.min[d] <= b.min[d] && a.max[d] >= b.max[d])
        }
    }
}
/// Polygon closure uses numeric equality; its two signed-zero endpoints remain distinct words.
pub fn same_position(a: &BitCoord, b: &BitCoord, dimensions: u32) -> bool {
    a.iter()
        .zip(b)
        .take(dimensions as usize)
        .all(|(x, y)| f64::from_bits(*x) == f64::from_bits(*y))
}
pub fn decoded_arc(table: &proto::ArcTable, id: usize, dimensions: u32) -> Result<Vec<BitCoord>> {
    let codec = Float64Codec::new(dimensions)?;
    let next = id.checked_add(1).context("arc ID overflow")?;
    let start = *table.offsets.get(id).context("invalid arc ID")? as usize;
    let end = *table.offsets.get(next).context("invalid arc ID")? as usize;
    let values = table
        .coordinates
        .get(start..end)
        .context("invalid arc offsets")?;
    let d = dimensions as usize;
    ensure!(values.len().is_multiple_of(d), "misaligned arc coordinates");
    let mut out = Vec::with_capacity(values.len() / d);
    for tuple in values.chunks_exact(d) {
        let mut p = [0; 3];
        p[..d].copy_from_slice(tuple);
        codec.restore(&p)?;
        out.push(p);
    }
    Ok(out)
}
