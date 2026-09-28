//! Vertex-aligned topology construction. No hidden noding, snapping, or repair.
use crate::{model::*, proto, Result};
use anyhow::{ensure, Context};
use std::collections::{hash_map::RandomState, HashMap, HashSet};
use std::hash::BuildHasher;

#[derive(Default)]
struct Neighbors {
    first: Option<BitCoord>,
    second: Option<BitCoord>,
    branched: bool,
}
impl Neighbors {
    fn add(&mut self, p: BitCoord) {
        if self.first == Some(p) || self.second == Some(p) {
            return;
        }
        if self.first.is_none() {
            self.first = Some(p);
        } else if self.second.is_none() {
            self.second = Some(p);
        } else {
            self.branched = true;
        }
    }
}

pub struct ArcBuilder {
    junctions: HashSet<BitCoord>,
    arcs: Vec<Vec<BitCoord>>,
    hashes: HashMap<u64, Vec<u32>>,
    hash_state: RandomState,
    max_arcs: usize,
    max_coordinates: usize,
    coordinates: usize,
}

impl ArcBuilder {
    pub fn new<'a>(
        geometries: impl IntoIterator<Item = &'a Geometry<BitCoord>>,
        limits: &Limits,
    ) -> Result<Self> {
        let mut junctions = HashSet::new();
        let mut neighbors: HashMap<BitCoord, Neighbors> = HashMap::new();
        let mut count = 0usize;
        for g in geometries {
            count = count
                .checked_add(g.coordinate_count())
                .context("coordinate count overflow")?;
            crate::budget::require(
                count <= limits.max_coordinates,
                "chunk coordinate limit exceeded",
            )?;
            for (path, _) in g.paths() {
                if let Some(first) = path.first() {
                    junctions.insert(*first);
                }
                if let Some(last) = path.last() {
                    junctions.insert(*last);
                }
                for s in path.windows(2) {
                    if s[0] == s[1] {
                        // Repeated input vertices are meaningful for lossless round trips.
                        junctions.insert(s[0]);
                        continue;
                    }
                    neighbors.entry(s[0]).or_default().add(s[1]);
                    neighbors.entry(s[1]).or_default().add(s[0]);
                }
            }
        }
        for (p, n) in neighbors {
            if n.branched || n.second.is_none() {
                junctions.insert(p);
            }
        }
        Ok(Self {
            junctions,
            arcs: vec![],
            hashes: HashMap::new(),
            hash_state: RandomState::new(),
            max_arcs: limits.max_arcs,
            max_coordinates: limits.max_coordinates,
            coordinates: 0,
        })
    }

    pub fn references(&mut self, path: &[BitCoord]) -> Result<Vec<u32>> {
        if path.is_empty() {
            return Ok(vec![]);
        }
        ensure!(path.len() >= 2, "arc path requires at least two positions");
        let mut refs = Vec::new();
        let mut start = 0;
        for end in 1..path.len() {
            if self.junctions.contains(&path[end]) || end + 1 == path.len() {
                refs.push(self.intern(&path[start..=end])?);
                start = end;
            }
        }
        Ok(refs)
    }

    fn intern(&mut self, path: &[BitCoord]) -> Result<u32> {
        let reversed = path.iter().cmp(path.iter().rev()).is_gt();
        let canonical: Vec<_> = if reversed {
            path.iter().rev().copied().collect()
        } else {
            path.to_vec()
        };
        let hash = self.hash_state.hash_one(&canonical);
        if let Some(candidates) = self.hashes.get(&hash) {
            for id in candidates {
                if self.arcs[*id as usize] == canonical {
                    return Ok((*id << 1) | u32::from(reversed));
                }
            }
        }
        crate::budget::require(
            self.arcs.len() < self.max_arcs && self.arcs.len() <= 0x7FFF_FFFF,
            "arc limit exceeded",
        )?;
        self.coordinates = self
            .coordinates
            .checked_add(canonical.len())
            .context("arc coordinate count overflow")?;
        crate::budget::require(
            self.coordinates <= self.max_coordinates,
            "arc coordinate limit exceeded",
        )?;
        let id = self.arcs.len() as u32;
        self.arcs.push(canonical);
        self.hashes.entry(hash).or_default().push(id);
        Ok((id << 1) | u32::from(reversed))
    }

    pub fn finish(self, dimensions: u32) -> Result<proto::ArcTable> {
        let mut table = proto::ArcTable {
            offsets: vec![0],
            coordinates: vec![],
        };
        ensure!(matches!(dimensions, 2 | 3), "dimensions must be 2 or 3");
        for arc in self.arcs {
            for p in arc {
                table
                    .coordinates
                    .extend_from_slice(&p[..dimensions as usize]);
            }
            table.offsets.push(
                table
                    .coordinates
                    .len()
                    .try_into()
                    .context("coordinate buffer exceeds uint32")?,
            );
        }
        Ok(table)
    }
}
