//! Spatial clustering for writers and a packed hierarchy over file-order chunk bounds.
use crate::{Dataset, Feature, proto::ChunkIndexEntry};

pub(crate) type Rect = [f64; 4];
pub(crate) const EMPTY: Rect = [
    f64::INFINITY,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
];
const FANOUT: usize = 16;

pub(crate) fn union(a: Rect, b: Rect) -> Rect {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

pub(crate) fn center(f: &Feature) -> Option<[f64; 2]> {
    let mut r = EMPTY;
    f.geometry
        .as_ref()?
        .visit(&mut |p| r = union(r, [p[0], p[1], p[0], p[1]]));
    (r[0] <= r[2]).then(|| [r[0].midpoint(r[2]), r[1].midpoint(r[3])])
}

// Spread 16 bits into the even positions of a Morton key.
fn spread(mut x: u32) -> u32 {
    x = (x | x << 8) & 0x00ff00ff;
    x = (x | x << 4) & 0x0f0f0f0f;
    x = (x | x << 2) & 0x33333333;
    (x | x << 1) & 0x55555555
}

fn key(v: f64, lo: f64, hi: f64) -> u32 {
    if hi == lo {
        return 0;
    }
    let t = if (hi - lo).is_finite() {
        (v - lo) / (hi - lo)
    } else {
        (v * 0.5 - lo * 0.5) / (hi * 0.5 - lo * 0.5)
    };
    spread((t * 65535.).round() as u32)
}

/// Physical layout chosen by the high-level writers.
#[non_exhaustive]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Partition {
    /// One Morton order over all layers.
    #[default]
    Spatial,
    /// Independent Morton order for each layer.
    Layer,
    /// Preserve input order within each layer.
    Sequential,
}

impl std::str::FromStr for Partition {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "spatial" => Ok(Self::Spatial),
            "layer" => Ok(Self::Layer),
            "sequential" => Ok(Self::Sequential),
            _ => Err("expected spatial, layer or sequential".into()),
        }
    }
}

pub(crate) fn morton([x, y]: [f64; 2], r: Rect) -> u32 {
    key(x, r[0], r[2]) | (key(y, r[1], r[3]) << 1)
}

// Offset in the spool, or feature index within the source layer.
// Non-finite coordinates are invalid input, so infinity marks an empty row.
pub(crate) struct Row {
    pub layer: u32,
    pub offset: u64,
    xy: [f64; 2],
    key: u32,
}
impl Row {
    pub fn new(layer: u32, offset: u64, f: &Feature) -> Self {
        Self {
            layer,
            offset,
            xy: center(f).unwrap_or([f64::INFINITY; 2]),
            key: 0,
        }
    }
}
pub(crate) fn order(rows: &mut [Row], mode: Partition, layers: usize) {
    if mode == Partition::Sequential {
        rows.sort_unstable_by_key(|r| (r.layer, r.offset));
        return;
    }
    let group = |r: &Row| {
        if mode == Partition::Layer {
            r.layer as usize
        } else {
            0
        }
    };
    let mut bounds = vec![EMPTY; if mode == Partition::Layer { layers } else { 1 }];
    for r in rows.iter() {
        let [x, y] = r.xy;
        if x.is_finite() {
            let b = &mut bounds[group(r)];
            *b = union(*b, [x, y, x, y]);
        }
    }
    for r in rows.iter_mut() {
        if r.xy[0].is_finite() {
            r.key = morton(r.xy, bounds[group(r)]);
        }
    }
    rows.sort_unstable_by_key(|r| (group(r), !r.xy[0].is_finite(), r.key, r.layer, r.offset));
}

/// Stable XY Morton order within each layer. Moves whole features, including IDs
/// and properties. Null and empty geometries follow spatial rows. Implicit row
/// numbers change; use explicit IDs if original order matters.
pub fn sort_dataset(dataset: &mut Dataset) {
    for layer in &mut dataset.layers {
        let r = layer
            .features
            .iter()
            .filter_map(center)
            .fold(EMPTY, |a, [x, y]| union(a, [x, y, x, y]));
        layer.features.sort_by_cached_key(|f| {
            center(f).map_or(u64::MAX, |[x, y]| u64::from(morton([x, y], r)))
        });
    }
}

fn bounds(e: &ChunkIndexEntry) -> Rect {
    e.bbox
        .as_ref()
        .map_or(EMPTY, |b| [b.min[0], b.min[1], b.max[0], b.max[1]])
}

pub(crate) struct PackedTree(Vec<Vec<Rect>>);
impl PackedTree {
    pub fn build(entries: &[ChunkIndexEntry]) -> Self {
        let mut levels = Vec::new();
        if entries.len() > FANOUT {
            let mut nodes: Vec<_> = entries
                .chunks(FANOUT)
                .map(|group| group.iter().map(bounds).fold(EMPTY, union))
                .collect();
            while nodes.len() > FANOUT {
                let next = nodes
                    .chunks(FANOUT)
                    .map(|g| g.iter().copied().fold(EMPTY, union))
                    .collect();
                levels.push(nodes);
                nodes = next;
            }
            levels.push(nodes);
        }
        Self(levels)
    }

    pub fn query(&self, entries: &[ChunkIndexEntry], q: Rect) -> Vec<usize> {
        let mut hits = vec![];
        self.visit(entries, q, self.0.len(), 0, &mut hits);
        hits
    }

    fn visit(
        &self,
        entries: &[ChunkIndexEntry],
        q: Rect,
        level: usize,
        start: usize,
        hits: &mut Vec<usize>,
    ) {
        let intersects = |r: Rect| r[0] <= q[2] && r[2] >= q[0] && r[1] <= q[3] && r[3] >= q[1];
        if level == 0 {
            for (i, e) in entries.iter().enumerate().skip(start).take(FANOUT) {
                if intersects(bounds(e)) {
                    hits.push(i);
                }
            }
        } else {
            for (i, &r) in self.0[level - 1]
                .iter()
                .enumerate()
                .skip(start)
                .take(FANOUT)
            {
                if intersects(r) {
                    self.visit(entries, q, level - 1, i * FANOUT, hits);
                }
            }
        }
    }
}
