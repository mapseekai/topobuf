//! Lossless coordinates. No arithmetic is applied to stored coordinate words.

use crate::{
    Result,
    error::{ResultExt, ensure},
    model::{BitCoord, Coord, Dimensions, Geometry},
    proto,
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Float64Codec {
    dimensions: Dimensions,
}

impl Float64Codec {
    pub(crate) fn new(dimensions: Dimensions) -> Self {
        Self { dimensions }
    }

    pub(crate) fn dimensions(&self) -> Dimensions {
        self.dimensions
    }

    pub(crate) fn encode(&self, p: &Coord) -> Result<BitCoord> {
        let mut bits = [0; 3];
        for (d, value) in p.iter().enumerate().take(self.dimensions.as_usize()) {
            ensure!(value.is_finite(), "non-finite coordinate");
            bits[d] = value.to_bits();
        }
        Ok(bits)
    }

    pub(crate) fn restore(&self, p: &BitCoord) -> Result<Coord> {
        let mut out = [0.0; 3];
        for (d, word) in p.iter().enumerate().take(self.dimensions.as_usize()) {
            out[d] = f64::from_bits(*word);
            ensure!(out[d].is_finite(), "non-finite coordinate bit pattern");
        }
        Ok(out)
    }

    pub(crate) fn geometry(&self, g: &Geometry) -> Result<Geometry<BitCoord>> {
        // Retain every vertex, including consecutive duplicates and ring endpoints.
        g.try_map(&mut |p| self.encode(p))
    }
}

pub(crate) fn extend_bounds(
    b: &mut Option<proto::BoundingBox>,
    p: &BitCoord,
    dimensions: Dimensions,
) {
    let p = p.map(f64::from_bits);
    let dims = dimensions.as_usize();
    let b = b.get_or_insert_with(|| proto::BoundingBox {
        min: p[..dims].to_vec(),
        max: p[..dims].to_vec(),
    });
    for (d, &value) in p.iter().enumerate().take(dims) {
        b.min[d] = b.min[d].min(value);
        b.max[d] = b.max[d].max(value);
    }
}

pub(crate) fn union_bounds(b: &mut Option<proto::BoundingBox>, other: Option<&proto::BoundingBox>) {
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

pub(crate) fn validate_bounds(b: &proto::BoundingBox, dimensions: Dimensions) -> Result<()> {
    let dims = dimensions.as_usize();
    ensure!(
        b.min.len() == dims && b.max.len() == dims,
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

pub(crate) fn contains(
    outer: Option<&proto::BoundingBox>,
    inner: Option<&proto::BoundingBox>,
) -> bool {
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
pub(crate) fn same_position(a: &BitCoord, b: &BitCoord, dimensions: Dimensions) -> bool {
    a.iter()
        .zip(b)
        .take(dimensions.as_usize())
        .all(|(x, y)| f64::from_bits(*x) == f64::from_bits(*y))
}

pub(crate) fn decoded_arc(
    table: &proto::ArcTable,
    id: usize,
    dimensions: Dimensions,
) -> Result<Vec<BitCoord>> {
    let codec = Float64Codec::new(dimensions);
    let next = id.checked_add(1).context("arc ID overflow")?;
    let start = *table.offsets.get(id).context("invalid arc ID")? as usize;
    let end = *table.offsets.get(next).context("invalid arc ID")? as usize;
    let values = table
        .coordinates
        .get(start..end)
        .context("invalid arc offsets")?;
    let d = dimensions.as_usize();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_dimensions_and_non_finite_words() {
        assert!(Dimensions::try_from(0).is_err());
        assert!(Dimensions::try_from(4).is_err());
        let c = Float64Codec::new(Dimensions::Xy);
        assert_eq!(c.dimensions(), Dimensions::Xy);
        assert!(c.encode(&[f64::NAN, 0.0, 0.0]).is_err());
        assert!(c.restore(&[f64::INFINITY.to_bits(), 0, 0]).is_err());
        assert!(
            Float64Codec::new(Dimensions::Xy)
                .encode(&[f64::NEG_INFINITY, 0.0, 0.0])
                .is_err()
        );
    }

    #[test]
    fn rejects_invalid_arc_offsets_and_ids() {
        let t = proto::ArcTable {
            offsets: vec![0, 1],
            coordinates: vec![0],
        };
        assert!(decoded_arc(&t, 0, Dimensions::Xy).is_err());
        assert!(decoded_arc(&t, usize::MAX, Dimensions::Xy).is_err());
    }
}
