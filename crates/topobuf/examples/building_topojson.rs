//! Benchmark-only GeoJSON -> unquantized TopoJSON export using the XYZ-preserving core.
use std::{error::Error, fs, time::Instant};
use topobuf::{EncodeOptions, geojson, topojson};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().collect();
    let input = args.get(1).ok_or("input GeoJSON is required")?;
    let output = args.get(2).ok_or("output TopoJSON is required")?;
    let start = Instant::now();
    let options = EncodeOptions::default();
    let bytes = fs::read(input)?;
    let dataset = geojson::from_slice(&bytes, "building", Some(4326), &options.limits)?;
    let read_parse_ms = start.elapsed().as_secs_f64() * 1000.0;
    let topology = topojson::to_value(&dataset, &options)?;
    let encoded = serde_json::to_vec(&topology)?;
    fs::write(output, &encoded)?;
    println!(
        "{}",
        serde_json::json!({
            "read_parse_ms": read_parse_ms,
            "total_ms": start.elapsed().as_secs_f64() * 1000.0,
            "bytes": encoded.len(),
        })
    );
    Ok(())
}
