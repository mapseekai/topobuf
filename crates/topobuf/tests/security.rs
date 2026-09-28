use serde_json::json;
use std::io::Cursor;
use topobuf::{
    codec::{self, ChunkInput},
    proto, *,
};
fn fixture() -> (Dataset, EncodeOptions) {
    let ds = geojson::from_value(
        &json!({"type":"LineString","coordinates":[[0,0],[1,0],[2,1]]}),
        "line",
        None,
        &Limits::default(),
    )
    .unwrap();
    let o = EncodeOptions {
        compression: Compression::None,

        ..Default::default()
    };
    (ds, o)
}
fn raw() -> (proto::DatasetMetadata, proto::Chunk) {
    let (ds, o) = fixture();
    let m = codec::metadata(&ds, &o).unwrap();
    let c = codec::encode_chunk(
        0,
        &[ChunkInput {
            layer_id: 0,
            row_start: 0,
            features: &ds.layers[0].features,
        }],
        &m,
        &o.limits,
    )
    .unwrap();
    (m, c)
}
#[test]
fn every_container_truncation_rejected() {
    let (ds, o) = fixture();
    let b = encode(&ds, &o).unwrap();
    for i in 0..b.len() {
        assert!(decode(&b[..i], &o.limits).is_err(), "prefix {i}");
    }
}
#[test]
fn every_single_bit_corruption_detected() {
    let (ds, o) = fixture();
    let b = encode(&ds, &o).unwrap();
    for i in 0..b.len() {
        let mut bad = b.clone();
        bad[i] ^= 1;
        assert!(decode(&bad, &o.limits).is_err(), "byte {i}");
    }
}
#[test]
fn declared_decompression_bomb_rejected() {
    let (ds, o) = fixture();
    let mut b = encode(&ds, &o).unwrap();
    let r = Reader::open(Cursor::new(&b), o.limits.clone()).unwrap();
    let off = r.index().entries[0].offset as usize;
    drop(r);
    b[off + 8..off + 16].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(decode(&b, &o.limits).is_err());
}
#[test]
fn invalid_offset_and_reference_rejected() {
    let (m, c) = raw();
    let mut bad = c.clone();
    bad.arcs.as_mut().unwrap().offsets[0] = 1;
    assert!(codec::decode_chunk(&bad, &m, &Limits::default()).is_err());
    let mut bad = c;
    if let Some(proto::layer::Geometry::Lines(l)) = &mut bad.layers[0].geometry {
        l.arc_refs[0] = u32::MAX;
    }
    assert!(codec::decode_chunk(&bad, &m, &Limits::default()).is_err());
}
#[test]
fn disconnected_arcs_rejected() {
    let (m, mut c) = raw();
    if let Some(proto::layer::Geometry::Lines(l)) = &mut c.layers[0].geometry {
        l.arc_refs.push(l.arc_refs[0]);
        l.geometry_offsets[1] += 1;
    }
    assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
}
#[test]
fn bad_bitmap_padding_rejected() {
    let (m, mut c) = raw();
    c.layers[0].geometry_validity = vec![0xff];
    assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
}
#[test]
fn null_with_nonempty_buffer_rejected() {
    let (m, mut c) = raw();
    c.layers[0].geometry_validity = vec![0];
    assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
}
#[test]
fn missing_bbox_rejected() {
    let (m, mut c) = raw();
    c.layers[0].bbox = None;
    assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
}
#[test]
fn schema_row_range_rejected() {
    let (m, mut c) = raw();
    c.layers[0].row_start = u64::MAX;
    assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
}
#[test]
fn decoded_geometry_budget() {
    let (m, c) = raw();
    let limits = Limits {
        max_expanded_coordinates: 1,
        ..Default::default()
    };
    assert!(codec::decode_chunk(&c, &m, &limits).is_err());
}
#[test]
fn dictionary_expansion_budget() {
    let (mut ds, o) = fixture();
    ds.schemas.clear();
    let mut f = ds.layers[0].features[0].clone();
    f.properties
        .insert("large".into(), json!("x".repeat(50000)));
    ds.layers[0].features = vec![f; 10];
    let m = codec::metadata(&ds, &o).unwrap();
    let c = codec::encode_chunk(
        0,
        &[ChunkInput {
            layer_id: 0,
            row_start: 0,
            features: &ds.layers[0].features,
        }],
        &m,
        &o.limits,
    )
    .unwrap();
    let limits = Limits {
        max_decoded_bytes: 100000,
        ..Default::default()
    };
    assert!(codec::decode_chunk(&c, &m, &limits).is_err());
}
#[test]
fn oversized_metadata_length_rejected() {
    let (ds, o) = fixture();
    let mut b = encode(&ds, &o).unwrap();
    b[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode(&b, &o.limits).is_err());
}
#[test]
fn unknown_codec_rejected() {
    let (ds, o) = fixture();
    let mut b = encode(&ds, &o).unwrap();
    let off = Reader::open(Cursor::new(&b), o.limits.clone())
        .unwrap()
        .index()
        .entries[0]
        .offset as usize;
    b[off + 4] = 255;
    assert!(decode(&b, &o.limits).is_err());
}
#[test]
fn unknown_protobuf_fields_can_be_skipped() {
    use prost::Message;
    let (m, c) = raw();
    let mut b = c.encode_to_vec();
    b.extend([0xa0, 0x06, 0x01]);
    topobuf::wire::preflight(&b, topobuf::wire::MessageKind::Chunk, &Limits::default()).unwrap();
    let c = proto::Chunk::decode(b.as_slice()).unwrap();
    assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_ok());
}
#[test]
fn arbitrary_small_inputs_do_not_panic() {
    let mut x = 27u64;
    for n in 0..512 {
        let mut b = vec![0; n % 128];
        for c in &mut b {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
            *c = (x >> 32) as u8;
        }
        assert!(std::panic::catch_unwind(|| decode(&b, &Limits::default())).is_ok());
        assert!(std::panic::catch_unwind(|| wkb::decode(&b, &Limits::default())).is_ok());
    }
}
#[test]
fn native_json_roundtrip_preserves_unknown_crs_xyz_empty_layer() {
    let mut ds = Dataset {
        name: "unknown".into(),
        dimensions: 3,
        layers: vec![Layer {
            name: "empty".into(),
            geometry_type: 5,
            features: vec![],
        }],
        ..Default::default()
    };
    ds.resolve_schemas(&Limits::default()).unwrap();
    let v = geojson::to_value(&ds, true).unwrap();
    let back = geojson::from_value(&v, "ignored", None, &Limits::default()).unwrap();
    assert_eq!(back, ds);
}
#[test]
fn native_json_crs_conflict() {
    let (ds, _) = fixture();
    let mut ds = ds;
    ds.srid = Some(3857);
    let v = geojson::to_value(&ds, true).unwrap();
    assert_eq!(
        geojson::from_value(&v, "ignored", None, &Limits::default()).unwrap(),
        ds
    );
    assert!(geojson::from_value(&v, "ignored", Some(4326), &Limits::default()).is_err());
}
