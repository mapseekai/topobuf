#![expect(
    clippy::unwrap_used,
    reason = "integration test helpers panic on unexpected errors"
)]
use prost::Message;
use serde_json::json;
use std::io::Cursor;
use topobuf::{
    Compression, EncodeOptions, Limits, Reader, codec, columnar, encode, geojson, proto, transport,
};
fn fixture() -> (proto::DatasetMetadata, proto::Chunk, Vec<u8>) {
    let ds=geojson::from_value(&json!({"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{"v":1},"geometry":{"type":"LineString","coordinates":[[0,0],[1,0],[1,1]]}},
        {"type":"Feature","properties":{"v":null},"geometry":{"type":"LineString","coordinates":[[1,1],[1,0],[0,0]]}}
    ]}),"lines",None,&Limits::default()).unwrap();
    let bytes = encode(
        &ds,
        &EncodeOptions {
            compression: Compression::None,
            ..Default::default()
        },
    )
    .unwrap();
    let mut reader = Reader::open(Cursor::new(&bytes), Limits::default()).unwrap();
    let m = reader.metadata().clone();
    let c = reader.read_chunk_proto(0).unwrap();
    (m, c, bytes)
}
#[test]
fn columnar_and_feature_decoder_accept_the_same_valid_data() {
    let (m, c, _) = fixture();
    columnar::validate(&c, &m, &Limits::default()).unwrap();
    codec::decode_chunk(&c, &m, &Limits::default()).unwrap();
}
#[test]
fn columnar_rejects_corrupt_structure_without_expanding_features() {
    let (m, c, _) = fixture();
    let mut cases = vec![];
    let mut b = c.clone();
    b.arcs.as_mut().unwrap().offsets[0] = 1;
    cases.push(b);
    let mut b = c.clone();
    b.arcs.as_mut().unwrap().coordinates[0] = f64::NAN.to_bits();
    cases.push(b);
    let mut b = c.clone();
    b.layers[0].geometry_validity = vec![0xff];
    cases.push(b);
    let mut b = c.clone();
    b.layers[0].row_start = u64::MAX;
    cases.push(b);
    let mut b = c.clone();
    b.layers[0].properties[0].int64_values.clear();
    cases.push(b);
    let mut b = c.clone();
    b.layers[0].bbox = None;
    cases.push(b);
    let mut b = c.clone();
    if let Some(proto::layer::Geometry::Lines(g)) = &mut b.layers[0].geometry {
        g.arc_refs[0] = u32::MAX;
    }
    cases.push(b);
    let mut b = c.clone();
    b.layers[0]
        .ids
        .as_mut()
        .unwrap()
        .string_values
        .push(u32::MAX);
    cases.push(b);
    for case in cases {
        assert!(columnar::validate(&case, &m, &Limits::default()).is_err());
    }
}
#[test]
fn columnar_coordinate_and_expansion_budgets() {
    let (m, c, _) = fixture();
    for l in [
        Limits {
            max_coordinates: 1,
            ..Default::default()
        },
        Limits {
            max_expanded_coordinates: 1,
            ..Default::default()
        },
        Limits {
            max_decoded_bytes: 32,
            ..Default::default()
        },
    ] {
        assert!(columnar::validate(&c, &m, &l).is_err());
    }
}
#[test]
fn range_catalog_and_frames_match_native_reader() {
    let (_, _, bytes) = fixture();
    let l = Limits::default();
    let tail = &bytes[bytes.len() - 24..];
    let f = transport::footer(tail, bytes.len() as u64, &l).unwrap();
    let n = transport::metadata_length(&bytes[..16], &l).unwrap();
    let index = &bytes[f.index_offset as usize..(f.index_offset + f.index_length) as usize];
    let (m, i) = transport::catalog(&bytes[..n + 16], tail, index, bytes.len() as u64, &l).unwrap();
    for e in i.entries {
        let frame = &bytes[e.offset as usize..(e.offset + e.length) as usize];
        let c = transport::chunk(frame, &e, &m, &l).unwrap();
        assert_eq!(c.id, e.chunk_id);
    }
}
#[test]
fn range_transport_rejects_truncation_crc_and_false_size() {
    let (m, _, bytes) = fixture();
    let l = Limits::default();
    let mut r = Reader::open(Cursor::new(&bytes), l.clone()).unwrap();
    let e = r.index().entries[0].clone();
    let frame = &bytes[e.offset as usize..(e.offset + e.length) as usize];
    for n in 0..frame.len() {
        assert!(transport::chunk(&frame[..n], &e, &m, &l).is_err());
    }
    let mut bad = frame.to_vec();
    bad[32] ^= 1;
    assert!(transport::chunk(&bad, &e, &m, &l).is_err());
    let mut bad = frame.to_vec();
    bad[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(transport::chunk(&bad, &e, &m, &l).is_err());
    let mut c = r.read_chunk_proto(0).unwrap();
    c.layers[0].row_start = u64::MAX;
    let raw = c.encode_to_vec();
    let mut bad = frame[..32].to_vec();
    bad[8..16].copy_from_slice(&(raw.len() as u64).to_le_bytes());
    bad[16..24].copy_from_slice(&(raw.len() as u64).to_le_bytes());
    bad[24..28].copy_from_slice(&crc32c::crc32c(&raw).to_le_bytes());
    bad.extend(raw);
    let entry = proto::ChunkIndexEntry {
        length: bad.len() as u64,
        ..e
    };
    assert!(transport::chunk(&bad, &entry, &m, &l).is_err());
}
#[test]
fn malformed_catalog_input_returns_errors_not_panics() {
    let l = Limits::default();
    for n in 0..128 {
        let bytes = vec![0u8; n];
        assert!(
            std::panic::catch_unwind(|| transport::catalog(&bytes, &bytes, &bytes, n as u64, &l))
                .unwrap()
                .is_err()
        );
    }
}
