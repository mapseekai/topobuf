use topobuf::{EncodeOptions, Limits, wkb};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ewkb = hex::decode("0101000020e6100000000000000000f03f0000000000000040")?;
    let bytes = wkb::to_topobuf(&ewkb, None, &EncodeOptions::default())?;
    let dataset = topobuf::decode(&bytes, &Limits::default())?;
    assert_eq!(dataset.source_srid, Some(4326));
    println!(
        "{} bytes; SRID {:?}; {} layer(s)",
        bytes.len(),
        dataset.srid,
        dataset.layers.len()
    );
    Ok(())
}
