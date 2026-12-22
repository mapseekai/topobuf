#![expect(
    clippy::unwrap_used,
    reason = "integration test helpers panic on unexpected errors"
)]
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Cursor;
use topobuf::{
    Dataset, Dimensions, EncodeOptions, Feature, Geometry, GeometryKind, Layer, Limits, Reader,
    codec::{self, ChunkInput},
    decode, encode,
    geojson::{self, CrsOutput},
    spool::{Spool, SpoolOptions},
    topojson, wkb,
};

fn sample(value: Value) -> Dataset {
    geojson::from_value(&json!({"type":"Feature","geometry":{"type":"Point","coordinates":[1,2]},"properties":{"v":value}}), "data", None, &Limits::default()).unwrap()
}
fn rt(ds: &Dataset) -> Dataset {
    decode(
        &encode(ds, &EncodeOptions::default()).unwrap(),
        &Limits::default(),
    )
    .unwrap()
}

#[test]
fn explicit_schema_and_metadata_survive_reencode() {
    for (kind, value) in [(9, json!(123456789)), (6, json!(0.5)), (4, Value::Null)] {
        let mut ds = sample(value);
        ds.metadata
            .insert("origin".into(), "original-source".into());
        ds.schemas.get_mut("data").unwrap().properties[0].r#type = kind;
        let first = rt(&ds);
        let second = rt(&first);
        assert_eq!(first.schemas, ds.schemas);
        assert_eq!(second.schemas, ds.schemas);
        assert_eq!(second.metadata, ds.metadata);
    }
}
#[test]
fn decimal_rounding_is_rejected() {
    for text in [
        "12345678901234567890.12345678",
        "9007199254740993.0",
        "0.100000000000000001",
    ] {
        let input = format!(
            "{{\"type\":\"Feature\",\"geometry\":{{\"type\":\"Point\",\"coordinates\":[1,2]}},\"properties\":{{\"v\":{text}}}}}"
        );
        assert!(
            geojson::from_slice(input.as_bytes(), "data", None, &Limits::default()).is_err(),
            "{text}"
        );
    }
}
#[test]
fn decimal_equivalent_notation_and_float32_checks() {
    for value in [
        json!(0.1),
        serde_json::from_str("1.2300e2").unwrap(),
        json!(-0.0),
    ] {
        rt(&sample(value));
    }
    let mut ds = sample(json!(1e40));
    ds.schemas.get_mut("data").unwrap().properties[0].r#type = 6;
    assert!(encode(&ds, &EncodeOptions::default()).is_err());
}
#[test]
fn empty_xyz_topojson_retains_complete_context() {
    let mut ds = Dataset {
        name: "empty-xyz".into(),
        dimensions: Dimensions::Xyz,
        wkt: "LOCAL_CS[\"grid\"]".into(),
        layers: vec![
            Layer {
                name: "z".into(),
                geometry_type: GeometryKind::Point,
                features: vec![Feature::new(Geometry::Point(None))],
            },
            Layer {
                name: "a".into(),
                geometry_type: GeometryKind::Polygon,
                features: vec![],
            },
        ],
        metadata: BTreeMap::from([("origin".into(), "test".into())]),
        ..Default::default()
    };
    ds.resolve_schemas(&Limits::default()).unwrap();
    let value = topojson::to_value(&ds, &EncodeOptions::default()).unwrap();
    let back = topojson::from_slice(
        &serde_json::to_vec(&value).unwrap(),
        None,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(back, ds);
}
#[test]
fn spool_keeps_wkt_empty_layers_and_schema() {
    let mut ds = sample(Value::Null);
    ds.srid = None;
    ds.wkt = "LOCAL_CS[\"custom\"]".into();
    ds.name = "original".into();
    ds.schemas.get_mut("data").unwrap().properties[0].r#type = 4;
    let mut s = Spool::new(
        Cursor::new(Vec::new()),
        SpoolOptions {
            name: "other".into(),
            ..Default::default()
        },
    )
    .unwrap();
    s.observe_context(&ds, Some(Dimensions::Xy)).unwrap();
    for l in &ds.layers {
        for f in &l.features {
            s.push_feature(
                &l.name,
                l.geometry_type,
                f.clone(),
                Some(Dimensions::Xy),
                None,
            )
            .unwrap();
        }
    }
    let bytes = s.write_to(Vec::new(), &EncodeOptions::default()).unwrap();
    assert_eq!(decode(&bytes, &Limits::default()).unwrap(), ds);
}
#[test]
fn aggregate_point_and_arc_coordinate_limit() {
    let ds = geojson::from_value(
        &json!({"type":"MultiPoint","coordinates":[[0,0],[1,1],[2,2]]}),
        "data",
        None,
        &Limits::default(),
    )
    .unwrap();
    let m = codec::metadata(&ds, &EncodeOptions::default()).unwrap();
    let c = codec::encode_chunk(
        0,
        &[ChunkInput {
            layer_id: 0,
            row_start: 0,
            features: &ds.layers[0].features,
        }],
        &m,
        &Limits::default(),
    )
    .unwrap();
    let limits = Limits {
        max_coordinates: 2,
        ..Default::default()
    };
    assert!(codec::decode_chunk(&c, &m, &limits).is_err());
}
#[test]
fn adaptive_chunks_fit_decoder_budget() {
    let mut ds = sample(json!("a"));
    ds.layers[0].features = vec![ds.layers[0].features[0].clone(); 80];
    for f in &mut ds.layers[0].features {
        f.geometry = Some(Geometry::Point(None));
        f.properties.insert("b".into(), json!(1));
        f.properties.insert("c".into(), json!(true));
    }
    ds.schemas.clear();
    ds.resolve_schemas(&Limits::default()).unwrap();
    let o = EncodeOptions {
        limits: Limits {
            max_decoded_bytes: 16 * 1024,
            ..Default::default()
        },
        ..Default::default()
    };
    let bytes = encode(&ds, &o).unwrap();
    let mut r = Reader::open(Cursor::new(bytes), o.limits.clone()).unwrap();
    assert!(r.index().entries.len() > 1);
    let mut total = 0;
    for i in 0..r.index().entries.len() {
        total += r
            .read_chunk(i)
            .unwrap()
            .layers
            .iter()
            .map(|l| l.features.len())
            .sum::<usize>();
    }
    assert_eq!(total, 80);
    // Per-chunk success does not waive the full-result materialization limit.
    assert!(r.read_all().is_err());
}
#[test]
fn standalone_ewkb_source_id_is_not_assumed_epsg() {
    let w = wkb::WkbGeometry {
        geometry: Geometry::Point(Some([1.0, 2.0, 0.0])),
        dimensions: Dimensions::Xy,
        srid: Some(910001),
    };
    let raw = wkb::encode(&w, wkb::Dialect::Ewkb, wkb::Endian::Little).unwrap();
    let ds = decode(
        &wkb::to_topobuf(&raw, None, &EncodeOptions::default()).unwrap(),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(ds.source_srid, Some(910001));
    assert_eq!(ds.srid, None);
    assert_eq!(ds.reference().ewkb_srid(), Some(910001));
}

#[test]
fn incremental_reader_and_callback_cancellation() {
    let mut ds = sample(json!(1));
    ds.layers[0].features = vec![ds.layers[0].features[0].clone(); 10];
    let bytes = encode(
        &ds,
        &EncodeOptions {
            chunk_features: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let limits = Limits {
        max_features: 1,
        ..Default::default()
    };
    let mut reader = Reader::open(Cursor::new(bytes), limits).unwrap();
    assert!(reader.read_all().is_err());
    let indexes = (0..reader.index().entries.len()).collect::<Vec<_>>();
    let mut rows = 0;
    assert_eq!(
        reader
            .for_each_feature(&indexes, &[0], |_, _| {
                rows += 1;
                Ok(())
            })
            .unwrap(),
        10
    );
    assert_eq!(rows, 10);
    assert!(reader.feature_at(0, 9).is_ok());
    assert!(reader.feature_at(0, 10).is_err());
    assert!(reader.for_each_feature(&[], &[9], |_, _| Ok(())).is_err());
    let mut calls = 0;
    assert!(
        reader
            .for_each_feature(&indexes, &[0], |_, _| {
                calls += 1;
                Err(std::io::Error::other("cancelled").into())
            })
            .is_err()
    );
    assert_eq!(calls, 1);
}

#[test]
fn typed_columns_survive_geojson_and_topojson() {
    for (kind, value) in [(9, json!(123456789)), (6, json!(0.5)), (4, Value::Null)] {
        let mut ds = sample(value);
        ds.schemas.get_mut("data").unwrap().properties[0].r#type = kind;
        let json = geojson::to_value(&ds, CrsOutput::Rfc7946).unwrap();
        let back = geojson::from_value(&json, "unused", None, &Limits::default()).unwrap();
        assert_eq!(rt(&back), ds);
        let json = topojson::to_value(&ds, &EncodeOptions::default()).unwrap();
        let back = topojson::from_slice(
            &serde_json::to_vec(&json).unwrap(),
            None,
            &Limits::default(),
        )
        .unwrap();
        assert_eq!(rt(&back), ds);
    }
}

#[test]
fn contradictory_spool_context_is_rejected() {
    let mut ds = sample(Value::Null);
    ds.metadata.insert("origin".into(), "first".into());
    let mut s = Spool::new(Cursor::new(Vec::new()), SpoolOptions::default()).unwrap();
    s.observe_context(&ds, Some(Dimensions::Xy)).unwrap();
    ds.metadata.insert("origin".into(), "second".into());
    assert!(s.observe_context(&ds, Some(Dimensions::Xy)).is_err());
    let mut s = Spool::new(Cursor::new(Vec::new()), SpoolOptions::default()).unwrap();
    s.observe_context(&ds, Some(Dimensions::Xy)).unwrap();
    ds.srid = None;
    ds.wkt = "LOCAL_CS[\"other\"]".into();
    assert!(s.observe_context(&ds, Some(Dimensions::Xy)).is_err());
}
