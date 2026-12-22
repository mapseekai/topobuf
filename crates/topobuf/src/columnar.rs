//! Validate flat buffers without expanding arcs or allocating Feature/property rows.
use crate::{
    Result, budget, codec, columns, coordinates,
    error::{ResultExt, ensure},
    model::{Dimensions, Limits},
    proto,
};
use prost::Message;
use std::collections::BTreeSet;

type Words = [u64; 3];
#[derive(Clone, Copy)]
struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
    present: bool,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: [0.; 3],
            max: [0.; 3],
            present: false,
        }
    }
}
impl Bounds {
    fn point(&mut self, p: &Words, d: usize) {
        for (i, &bits) in p.iter().enumerate().take(d) {
            let v = f64::from_bits(bits);
            if self.present {
                self.min[i] = self.min[i].min(v);
                self.max[i] = self.max[i].max(v);
            } else {
                self.min[i] = v;
                self.max[i] = v;
            }
        }
        self.present = true;
    }
    fn merge(&mut self, b: &Self, d: usize) {
        if !b.present {
            return;
        }
        if !self.present {
            *self = *b;
            return;
        }
        for i in 0..d {
            self.min[i] = self.min[i].min(b.min[i]);
            self.max[i] = self.max[i].max(b.max[i]);
        }
    }
    fn enclosed(&self, b: Option<&proto::BoundingBox>, d: usize) -> bool {
        !self.present
            || b.is_some_and(|b| (0..d).all(|i| b.min[i] <= self.min[i] && b.max[i] >= self.max[i]))
    }
}
struct ArcInfo {
    first: Words,
    last: Words,
    points: usize,
    bounds: Bounds,
}
fn tuple(values: &[u64], i: usize, d: usize) -> Words {
    let mut p = [0; 3];
    p[..d].copy_from_slice(&values[i * d..(i + 1) * d]);
    p
}
fn offset(values: &[u32], parents: usize, children: usize) -> Result<()> {
    codec::validate_offsets(values, parents, children)
}
fn range(values: &[u32], i: usize) -> std::ops::Range<usize> {
    values[i] as usize..values[i + 1] as usize
}
fn bounds(b: Option<&proto::BoundingBox>, d: usize) -> Result<()> {
    if let Some(b) = b {
        coordinates::validate_bounds(b, Dimensions::try_from(d as u32)?)?;
    }
    Ok(())
}
fn charge(total: &mut usize, n: usize, max: usize, reason: &'static str) -> Result<()> {
    *total = total.checked_add(n).context("columnar count overflow")?;
    budget::require(*total <= max, reason)
}

struct Paths<'a> {
    arcs: &'a [ArcInfo],
    d: usize,
    expanded: usize,
    limit: usize,
}
impl Paths<'_> {
    fn path(&mut self, refs: &[u32], ring: bool, out: &mut Bounds) -> Result<()> {
        let mut first = None;
        let mut last = None;
        let mut count = 0usize;
        for &r in refs {
            let a = self
                .arcs
                .get((r >> 1) as usize)
                .context("arc reference out of range")?;
            let (start, end) = if r & 1 == 0 {
                (a.first, a.last)
            } else {
                (a.last, a.first)
            };
            if let Some(previous) = last {
                ensure!(previous == start, "disconnected arcs");
            }
            let n = a.points - usize::from(last.is_some());
            count = count.checked_add(n).context("path count overflow")?;
            charge(
                &mut self.expanded,
                n,
                self.limit,
                "expanded coordinate budget exceeded",
            )?;
            if first.is_none() {
                first = Some(start);
            }
            last = Some(end);
            out.merge(&a.bounds, self.d);
        }
        if ring {
            let dimensions = Dimensions::try_from(self.d as u32)?;
            ensure!(
                count >= 4
                    && first
                        .zip(last)
                        .is_some_and(|(a, b)| coordinates::same_position(&a, &b, dimensions)),
                "ring is too short or not closed"
            );
        } else {
            ensure!(count == 0 || count >= 2, "line is too short");
        }
        Ok(())
    }
}

fn property(
    c: &proto::PropertyColumn,
    s: &proto::PropertySchema,
    strings: &[String],
    n: usize,
) -> Result<()> {
    ensure!(
        strings.get(c.name as usize) == Some(&s.name) && c.r#type == s.r#type,
        "column/schema mismatch"
    );
    columns::validate_bitmap(&c.validity, n)?;
    columns::validate_bitmap(&c.presence, n)?;
    let lengths = [
        c.bool_values.len(),
        c.int32_values.len(),
        c.uint32_values.len(),
        c.int64_values.len(),
        c.uint64_values.len(),
        c.float32_values.len(),
        c.float64_values.len(),
        c.string_values.len(),
        c.timestamp_millis_values.len(),
    ];
    for (i, len) in lengths.iter().enumerate() {
        ensure!(
            *len == if i + 1 == c.r#type as usize { n } else { 0 },
            "column value length/type mismatch"
        );
    }
    for &index in &c.string_values {
        ensure!((index as usize) < strings.len(), "invalid string index");
    }
    for i in 0..n {
        let valid = columns::bit(&c.validity, i);
        let present = columns::bit(&c.presence, i);
        ensure!(present || !valid, "absent property has valid value");
        if valid && c.r#type == 6 {
            ensure!(c.float32_values[i].is_finite(), "non-finite float property");
        }
        if valid && c.r#type == 7 {
            ensure!(
                c.float64_values[i].is_finite(),
                "non-finite double property"
            );
        }
    }
    Ok(())
}
fn ids(c: &proto::IdColumn, kind: i32, strings: usize, n: usize) -> Result<()> {
    ensure!(c.r#type == kind, "ID schema mismatch");
    columns::validate_bitmap(&c.validity, n)?;
    ensure!(
        c.uint64_values.len() == if kind == 1 { n } else { 0 },
        "ID uint64 length mismatch"
    );
    ensure!(
        c.string_values.len() == if kind == 2 { n } else { 0 },
        "ID string length mismatch"
    );
    ensure!(
        c.int64_values.len() == if kind == 3 { n } else { 0 },
        "ID int64 length mismatch"
    );
    ensure!(
        kind != 0 || c.validity.is_empty(),
        "implicit IDs have validity data"
    );
    ensure!(
        c.string_values.iter().all(|&i| (i as usize) < strings),
        "ID dictionary index out of range"
    );
    Ok(())
}

/// Validates flat chunk buffers without expanding arcs or allocating feature rows.
///
/// # Errors
///
/// Returns an error if metadata, offsets, arcs, bitmaps, bounds, or budgets are invalid.
pub fn validate(c: &proto::Chunk, m: &proto::DatasetMetadata, limits: &Limits) -> Result<()> {
    codec::validate_metadata(m, limits)?;
    let d = m.dimensions as usize;
    bounds(c.bbox.as_ref(), d)?;
    let strings = &c.strings.as_ref().context("missing dictionary")?.values;
    ensure!(
        strings.first().is_some_and(String::is_empty),
        "dictionary zero must be empty"
    );
    budget::require(
        strings.len() <= limits.max_strings,
        "dictionary count budget exceeded",
    )?;
    budget::require(
        c.layers.len() <= limits.max_layers,
        "layer count budget exceeded",
    )?;
    let table = c.arcs.as_ref().context("missing arc table")?;
    ensure!(!table.offsets.is_empty(), "missing arc offset sentinel");
    let arc_count = table.offsets.len() - 1;
    budget::require(arc_count <= limits.max_arcs, "arc count budget exceeded")?;
    offset(&table.offsets, arc_count, table.coordinates.len())?;
    ensure!(
        table
            .offsets
            .iter()
            .all(|v| (*v as usize).is_multiple_of(d)),
        "misaligned arc offset"
    );
    let raw = c.encoded_len();
    budget::require(
        raw <= limits.max_proto_bytes,
        "protobuf byte budget exceeded",
    )?;
    // Includes protobuf vectors, owned JS output copies, string objects and arc summaries.
    let memory = raw
        .checked_mul(4)
        .and_then(|n| n.checked_add(arc_count.checked_mul(128)?))
        .and_then(|n| n.checked_add(strings.len().checked_mul(64)?))
        .context("columnar memory overflow")?;
    budget::require(
        memory <= limits.max_decoded_bytes,
        "columnar memory budget exceeded",
    )?;
    let mut stored = table.coordinates.len() / d;
    budget::require(
        stored <= limits.max_coordinates,
        "stored coordinate budget exceeded",
    )?;
    let mut infos = Vec::new();
    infos.try_reserve_exact(arc_count)?;
    for i in 0..arc_count {
        let v = &table.coordinates[range(&table.offsets, i)];
        let n = v.len() / d;
        ensure!(n >= 2, "arc requires two points");
        let mut b = Bounds::default();
        for j in 0..n {
            let p = tuple(v, j, d);
            ensure!(
                p[..d].iter().all(|&w| f64::from_bits(w).is_finite()),
                "non-finite coordinate bits"
            );
            b.point(&p, d);
        }
        infos.push(ArcInfo {
            first: tuple(v, 0, d),
            last: tuple(v, n - 1, d),
            points: n,
            bounds: b,
        });
    }
    let mut paths = Paths {
        arcs: &infos,
        d,
        expanded: 0,
        limit: limits.max_expanded_coordinates,
    };
    let mut layer_ids = BTreeSet::new();
    let mut rows = 0usize;
    for l in &c.layers {
        ensure!(layer_ids.insert(l.layer_id), "duplicate chunk layer");
        let s = m
            .layers
            .get(l.layer_id as usize)
            .context("invalid layer ID")?;
        ensure!(
            l.geometry_type == s.geometry_type && strings.get(l.name as usize) == Some(&s.name),
            "layer/schema mismatch"
        );
        let n = l.feature_count as usize;
        charge(
            &mut rows,
            n,
            limits.max_features,
            "chunk feature budget exceeded",
        )?;
        ensure!(
            l.row_start
                .checked_add(n as u64)
                .is_some_and(|end| end <= s.feature_count),
            "layer row range exceeds schema"
        );
        bounds(l.bbox.as_ref(), d)?;
        ensure!(
            coordinates::contains(c.bbox.as_ref(), l.bbox.as_ref()),
            "layer bbox outside chunk"
        );
        ids(
            l.ids.as_ref().context("missing ID column")?,
            s.id_type,
            strings.len(),
            n,
        )?;
        ensure!(
            l.properties.len() == s.properties.len(),
            "property schema count mismatch"
        );
        for (col, def) in l.properties.iter().zip(&s.properties) {
            property(col, def, strings, n)?;
        }
        columns::validate_bitmap(&l.geometry_validity, n)?;
        let g = l.geometry.as_ref().context("missing geometry buffers")?;
        use proto::layer::Geometry as G;
        let (go, kind) = match g {
            G::Points(g) => {
                ensure!(
                    g.coordinates.len().is_multiple_of(d),
                    "misaligned point buffer"
                );
                offset(&g.geometry_offsets, n, g.coordinates.len() / d)?;
                ensure!(
                    g.geometry_offsets.windows(2).all(|w| w[1] - w[0] <= 1),
                    "Point has multiple positions"
                );
                (&g.geometry_offsets, 1)
            }
            G::Multipoints(g) => {
                ensure!(
                    g.coordinates.len().is_multiple_of(d),
                    "misaligned multipoint buffer"
                );
                offset(&g.geometry_offsets, n, g.coordinates.len() / d)?;
                (&g.geometry_offsets, 2)
            }
            G::Lines(g) => {
                offset(&g.geometry_offsets, n, g.arc_refs.len())?;
                (&g.geometry_offsets, 3)
            }
            G::Multilines(g) => {
                ensure!(!g.part_offsets.is_empty(), "missing part sentinel");
                offset(&g.part_offsets, g.part_offsets.len() - 1, g.arc_refs.len())?;
                offset(&g.geometry_offsets, n, g.part_offsets.len() - 1)?;
                (&g.geometry_offsets, 4)
            }
            G::Polygons(g) => {
                ensure!(!g.ring_offsets.is_empty(), "missing ring sentinel");
                offset(&g.ring_offsets, g.ring_offsets.len() - 1, g.arc_refs.len())?;
                offset(&g.geometry_offsets, n, g.ring_offsets.len() - 1)?;
                (&g.geometry_offsets, 5)
            }
            G::Multipolygons(g) => {
                ensure!(
                    !g.ring_offsets.is_empty() && !g.polygon_offsets.is_empty(),
                    "missing polygon sentinel"
                );
                offset(&g.ring_offsets, g.ring_offsets.len() - 1, g.arc_refs.len())?;
                offset(
                    &g.polygon_offsets,
                    g.polygon_offsets.len() - 1,
                    g.ring_offsets.len() - 1,
                )?;
                offset(&g.geometry_offsets, n, g.polygon_offsets.len() - 1)?;
                (&g.geometry_offsets, 6)
            }
        };
        ensure!(kind == l.geometry_type, "geometry oneof/type mismatch");
        let point_values = match g {
            G::Points(g) => Some(&g.coordinates),
            G::Multipoints(g) => Some(&g.coordinates),
            _ => None,
        };
        let mut actual = Bounds::default();
        if let Some(v) = point_values {
            charge(
                &mut stored,
                v.len() / d,
                limits.max_coordinates,
                "aggregate stored coordinate budget exceeded",
            )?;
            charge(
                &mut paths.expanded,
                v.len() / d,
                limits.max_expanded_coordinates,
                "expanded coordinate budget exceeded",
            )?;
            for i in 0..v.len() / d {
                let p = tuple(v, i, d);
                ensure!(
                    p[..d].iter().all(|&w| f64::from_bits(w).is_finite()),
                    "non-finite point bits"
                );
                actual.point(&p, d);
            }
        }
        for i in 0..n {
            if !columns::bit(&l.geometry_validity, i) {
                ensure!(go[i] == go[i + 1], "NULL geometry has positions");
                continue;
            }
            match g {
                G::Points(_) | G::Multipoints(_) => {}
                G::Lines(g) => paths.path(&g.arc_refs[range(go, i)], false, &mut actual)?,
                G::Multilines(g) => {
                    for j in range(go, i) {
                        paths.path(&g.arc_refs[range(&g.part_offsets, j)], false, &mut actual)?;
                    }
                }
                G::Polygons(g) => {
                    for j in range(go, i) {
                        paths.path(&g.arc_refs[range(&g.ring_offsets, j)], true, &mut actual)?;
                    }
                }
                G::Multipolygons(g) => {
                    for j in range(go, i) {
                        for k in range(&g.polygon_offsets, j) {
                            paths.path(
                                &g.arc_refs[range(&g.ring_offsets, k)],
                                true,
                                &mut actual,
                            )?;
                        }
                    }
                }
            }
        }
        ensure!(
            actual.enclosed(l.bbox.as_ref(), d),
            "layer bbox does not contain geometry"
        );
    }
    ensure!(
        coordinates::contains(m.bbox.as_ref(), c.bbox.as_ref()),
        "chunk bbox outside dataset"
    );
    Ok(())
}
