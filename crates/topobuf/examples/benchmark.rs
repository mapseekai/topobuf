use serde_json::json;
use std::{
    collections::BTreeMap,
    error::Error,
    io::{Cursor, Write},
    time::Instant,
};
use topobuf::{
    Compression, Dataset, EncodeOptions, Feature, FeatureId, Geometry, GeometryKind, Layer, Limits,
    Reader, geojson::CrsOutput,
};

// Synthetic adjacent square grid, not a production data performance guarantee.
fn main() -> Result<(), Box<dyn Error>> {
    let side: u32 = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "64".into())
        .parse()?;
    if !(1..=512).contains(&side) {
        return Err("grid side must be 1..=512".into());
    }
    let mut features = Vec::new();
    for y in 0..side {
        for x in 0..side {
            let x = f64::from(x);
            let y = f64::from(y);
            let ring = vec![
                [x, y, 0.],
                [x + 1., y, 0.],
                [x + 1., y + 1., 0.],
                [x, y + 1., 0.],
                [x, y, 0.],
            ];
            features.push(Feature {
                id: Some(FeatureId::Unsigned(features.len() as u64)),
                geometry: Some(Geometry::Polygon(vec![ring])),
                properties: BTreeMap::from([("category".into(), json!("parcel"))]),
            });
        }
    }
    let count = features.len();
    let mut dataset = Dataset {
        name: "synthetic-grid".into(),
        srid: Some(3857),
        layers: vec![Layer {
            name: "parcels".into(),
            geometry_type: GeometryKind::Polygon,
            features,
        }],
        ..Default::default()
    };
    dataset.resolve_schemas(&Limits::default())?;
    let json_bytes = serde_json::to_vec(&topobuf::geojson::to_value(&dataset, CrsOutput::Native)?)?;
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&json_bytes)?;
    let gz_bytes = gz.finish()?;
    let mut results = Vec::new();
    for compression in [
        Compression::None,
        Compression::Gzip,
        Compression::Brotli,
        Compression::Zstd,
    ] {
        let options = EncodeOptions {
            compression,

            chunk_features: 10_000,
            ..Default::default()
        };
        let t = Instant::now();
        let bytes = topobuf::encode(&dataset, &options)?;
        let encode_ms = t.elapsed().as_secs_f64() * 1000.;
        let t = Instant::now();
        let decoded = topobuf::decode(&bytes, &Limits::default())?;
        let decode_ms = t.elapsed().as_secs_f64() * 1000.;
        if decoded != dataset {
            return Err("semantic roundtrip mismatch".into());
        }
        let mut reader = Reader::open(Cursor::new(&bytes), Limits::default())?;
        let report = reader.validate()?;
        results.push(json!({"codec":format!("{compression:?}"),"bytes":bytes.len(),"encode_ms":encode_ms,"decode_ms":decode_ms,"validation":report}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"dataset":"synthetic adjacent square grid","side":side,"features":count,"geojson_bytes":json_bytes.len(),"geojson_gzip_bytes":gz_bytes.len(),"results":results,"notes":"One measured run per codec; no peak-RSS measurement; includes topology construction in encode; not a representative cross-format benchmark."})
        )?
    );
    Ok(())
}
