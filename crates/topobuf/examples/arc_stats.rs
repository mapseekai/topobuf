//! Count stored arcs with multiple references and with multiple owning layers.
use anyhow::{Context, Result};
use std::fs::File;
use topobuf::{proto::layer::Geometry as G, Limits, Reader};

fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .context("expected a TopoBuf file")?;
    let mut reader = Reader::open(File::open(path)?, Limits::default())?;
    let chunks = reader.index().entries.len();
    let (mut stored, mut shared, mut cross, mut references) = (0usize, 0usize, 0usize, 0usize);
    for i in 0..chunks {
        let chunk = reader.read_chunk_proto(i)?;
        let n = chunk
            .arcs
            .context("missing arc table")?
            .offsets
            .len()
            .checked_sub(1)
            .context("invalid offsets")?;
        let mut owners = vec![(None, false, false); n];
        stored += n;
        for layer in chunk.layers {
            let refs = match layer.geometry {
                Some(G::Lines(g)) => g.arc_refs,
                Some(G::Multilines(g)) => g.arc_refs,
                Some(G::Polygons(g)) => g.arc_refs,
                Some(G::Multipolygons(g)) => g.arc_refs,
                _ => continue,
            };
            references += refs.len();
            for r in refs {
                let (first, reused, mixed) = owners
                    .get_mut((r >> 1) as usize)
                    .context("invalid arc reference")?;
                *reused |= first.is_some();
                *mixed |= *first.get_or_insert(layer.layer_id) != layer.layer_id;
            }
        }
        for (_, reused, mixed) in owners {
            shared += usize::from(reused);
            cross += usize::from(mixed);
        }
    }
    println!(
        "{}",
        serde_json::json!({"chunks":chunks,"stored":stored,"shared":shared,"cross":cross,"references":references})
    );
    Ok(())
}
