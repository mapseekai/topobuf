//! In-place external sort. Each run consists of ordered buckets. Only a prefix
//! and a bounded read buffer per run are live during the final merge.
use crate::error::ensure;
use crate::{
    Limits, Partition, Result,
    spatial::{self, EMPTY, Rect},
};
use std::{
    cell::RefCell,
    cmp::Reverse,
    collections::BinaryHeap,
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    rc::Rc,
};

pub(super) const PREFIX: usize = 28;
pub(super) const RUN_BYTES: usize = 8 << 20;
const READ_POOL: usize = 8 << 20;

#[derive(Default)]
pub(super) struct Extents {
    global: Option<Rect>,
    layers: Vec<Rect>,
}

impl Extents {
    pub fn observe(&mut self, layer: u32, xy: [f64; 2]) {
        let i = layer as usize;
        if self.layers.len() <= i {
            self.layers.resize(i + 1, EMPTY);
        }
        let [x, y] = xy;
        if x.is_finite() {
            let p = [x, y, x, y];
            self.global = Some(spatial::union(self.global.unwrap_or(EMPTY), p));
            self.layers[i] = spatial::union(self.layers[i], p);
        }
    }
}

// Lexicographic order. For spatial ties the layer precedes the source
// position. For layer mode the layer precedes the Morton key.
type Key = (u64, u64);
struct Order {
    mode: Partition,
    bounds: Extents,
    limits: Limits,
}

#[derive(Clone, Copy)]
pub(super) struct Head {
    pub layer: u32,
    pub header: usize,
    pub body: usize,
    key: Key,
}
impl Order {
    fn parse(&self, b: &[u8]) -> Result<Head> {
        let word = |p: usize| -> Result<u32> {
            let bytes: [u8; 4] = b
                .get(p..p + 4)
                .and_then(|s| s.try_into().ok())
                .ok_or_else(|| crate::Error::format("truncated spool prefix"))?;
            Ok(u32::from_le_bytes(bytes))
        };
        let header = word(0)? as usize;
        let body = word(4)? as usize;
        let layer = word(8)?;
        ensure!(
            header <= self.limits.max_proto_bytes
                && body <= self.limits.max_input_bytes
                && header
                    .checked_add(body)
                    .and_then(|n| n.checked_add(PREFIX))
                    .is_some(),
            "corrupt spool record length"
        );
        ensure!(
            (layer as usize) < self.bounds.layers.len(),
            "corrupt spool layer"
        );
        let x_bytes: [u8; 8] = b
            .get(12..20)
            .and_then(|s| s.try_into().ok())
            .ok_or_else(|| crate::Error::format("truncated spool prefix"))?;
        let y_bytes: [u8; 8] = b
            .get(20..28)
            .and_then(|s| s.try_into().ok())
            .ok_or_else(|| crate::Error::format("truncated spool prefix"))?;
        let xy = [f64::from_le_bytes(x_bytes), f64::from_le_bytes(y_bytes)];
        let m = if self.mode == Partition::Sequential {
            0
        } else if !xy[0].is_finite() {
            u64::MAX
        } else {
            let rect = if self.mode == Partition::Layer {
                self.bounds.layers[layer as usize]
            } else {
                self.bounds.global.unwrap_or(EMPTY)
            };
            u64::from(spatial::morton(xy, rect))
        };
        let key = if self.mode == Partition::Spatial {
            (m, u64::from(layer))
        } else {
            (u64::from(layer), m)
        };
        Ok(Head {
            header,
            body,
            layer,
            key,
        })
    }

    // Map the leading Morton byte (or layer and leading byte) monotonically
    // to 256 buckets. Concatenation must preserve full key order.
    fn bucket(&self, (first, second): Key) -> usize {
        let prefix = |k: u64| (k >> 24).min(255);
        if self.mode == Partition::Spatial {
            prefix(first) as usize
        } else {
            ((first * 256 + prefix(second)) / self.bounds.layers.len() as u64) as usize
        }
    }

    fn runs<S: Read + Write + Seek>(
        &self,
        file: &mut S,
        bytes: u64,
        limit: usize,
    ) -> Result<Vec<(u64, u64)>> {
        let mut data = vec![0; bytes.min(limit as u64) as usize];
        let mut runs = Vec::new();
        let mut base = 0;
        while base < bytes {
            let n = (bytes - base).min(data.len() as u64) as usize;
            file.seek(SeekFrom::Start(base))?;
            file.read_exact(&mut data[..n])?;
            let mut buckets: [Vec<(Key, usize, usize)>; 256] = std::array::from_fn(|_| Vec::new());
            let mut last = None;
            let mut sorted = true;
            let mut pos = 0;
            while n - pos >= PREFIX {
                let h = self.parse(&data[pos..])?;
                let end = pos
                    .checked_add(PREFIX + h.header + h.body)
                    .ok_or_else(|| crate::Error::format("spool offset overflow"))?;
                ensure!(end as u64 <= bytes - base, "truncated spool record");
                if end > n {
                    // A single large record already forms a sorted run.
                    if pos == 0 {
                        pos = end;
                    }
                    break;
                }
                sorted &= last.is_none_or(|k| k <= h.key);
                last = Some(h.key);
                buckets[self.bucket(h.key)].push((h.key, pos, end));
                pos = end;
            }
            ensure!(pos > 0, "truncated spool prefix");
            if !sorted {
                file.seek(SeekFrom::Start(base))?;
                let mut out = BufWriter::with_capacity(256 << 10, &mut *file);
                for bucket in &mut buckets {
                    // Offset breaks ties within the run, run number across runs.
                    bucket.sort_unstable();
                    for &(_, start, end) in bucket.iter() {
                        out.write_all(&data[start..end])?;
                    }
                }
                out.flush()?;
            }
            runs.push((base, base + pos as u64));
            base += pos as u64;
        }
        Ok(runs)
    }
}

// BufReader only seeks when it refills, never for each small record.
struct Window<S> {
    file: Rc<RefCell<S>>,
    pos: u64,
    end: u64,
}
impl<S: Read + Seek> Read for Window<S> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = (self.end - self.pos).min(b.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        let mut file = self.file.borrow_mut();
        file.seek(SeekFrom::Start(self.pos))?;
        let got = file.read(&mut b[..n])?;
        self.pos += got as u64;
        Ok(got)
    }
}

struct Run<S> {
    input: BufReader<Window<S>>,
    remaining: u64,
    head: Option<Head>,
}
pub(super) struct Merge<S> {
    order: Order,
    runs: Vec<Run<S>>,
    queue: BinaryHeap<Reverse<(Key, usize)>>,
}
impl<S: Read + Write + Seek> Merge<S> {
    pub fn new(
        mut file: S,
        bytes: u64,
        bounds: Extents,
        mode: Partition,
        limits: Limits,
        limit: usize,
    ) -> Result<Self> {
        let order = Order {
            mode,
            bounds,
            limits,
        };
        let ranges = order.runs(&mut file, bytes, limit)?;
        let cap = (READ_POOL / ranges.len().max(1)).clamp(1024, 128 << 10);
        let file = Rc::new(RefCell::new(file));
        let mut merge = Self {
            order,
            runs: Vec::new(),
            queue: BinaryHeap::new(),
        };
        for (pos, end) in ranges {
            let window = Window {
                file: file.clone(),
                pos,
                end,
            };
            let i = merge.runs.len();
            merge.runs.push(Run {
                input: BufReader::with_capacity(cap, window),
                remaining: end - pos,
                head: None,
            });
            merge.advance(i)?;
        }
        Ok(merge)
    }
    fn advance(&mut self, i: usize) -> Result<()> {
        let r = &mut self.runs[i];
        if r.remaining != 0 {
            let mut b = [0; PREFIX];
            r.input.read_exact(&mut b)?;
            let head = self.order.parse(&b)?;
            let size = (PREFIX + head.header + head.body) as u64;
            ensure!(size <= r.remaining, "truncated spool run");
            r.remaining -= size;
            r.head = Some(head);
            self.queue.push(Reverse((head.key, i)));
        }
        Ok(())
    }
    pub fn pop(&mut self, buf: &mut Vec<u8>) -> Result<Option<Head>> {
        let Some(Reverse((_, i))) = self.queue.pop() else {
            return Ok(None);
        };
        let r = &mut self.runs[i];
        let h = r.head.take().expect("queued run has a head");
        buf.resize(h.header + h.body, 0);
        r.input.read_exact(buf)?;
        self.advance(i)?;
        Ok(Some(h))
    }
}
