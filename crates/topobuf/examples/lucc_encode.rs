//! Benchmark-only entry point with an explicit 8-million-coordinate input budget.
use anyhow::{Context, Result};
use std::{fs, io::BufWriter};
use topobuf::{geojson, topojson, write_dataset, EncodeOptions};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let mode = args.get(1).context("mode required")?;
    let input = args.get(2).context("input required")?;
    let output = args.get(3).context("output required")?;
    let mut options = EncodeOptions::default();
    options.limits.max_coordinates = 8_000_000;
    options.limits.max_expanded_coordinates = 16_000_000;
    if mode == "topojson" {
        options.limits.max_proto_bytes = 256 * 1024 * 1024;
        options.limits.max_decoded_bytes = 2 * 1024 * 1024 * 1024;
    } else {
        options.compression = mode.parse()?;
    }
    let bytes = fs::read(input)?;
    let dataset = geojson::from_slice(&bytes, "lucc", Some(4326), &options.limits)?;
    if mode == "topojson" {
        let value = topojson::to_value(&dataset, &options)?;
        serde_json::to_writer(BufWriter::new(fs::File::create(output)?), &value)?;
    } else {
        write_dataset(
            BufWriter::new(fs::File::create(output)?),
            &dataset,
            &options,
        )?;
    }
    Ok(())
}
