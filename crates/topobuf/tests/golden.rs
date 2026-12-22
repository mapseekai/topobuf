#![expect(
    clippy::unwrap_used,
    reason = "integration test helpers panic on unexpected errors"
)]
use topobuf::{Limits, decode};
#[test]
fn legacy_point_is_not_claimed_lossless() {
    let error = decode(
        include_bytes!("fixtures/point-v01.topobuf"),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("re-export legacy 0.1"));
}
#[test]
fn legacy_adjacent_is_not_claimed_lossless() {
    assert!(
        decode(
            include_bytes!("fixtures/adjacent-v01.topobuf"),
            &Limits::default()
        )
        .is_err()
    );
}

fn verify_exact_binary(encoded: &[u8], original: &[u8]) {
    use topobuf::wkb::{self, Dialect, Endian, WkbGeometry};
    let ds = decode(encoded, &Limits::default()).unwrap();
    let g = WkbGeometry {
        geometry: ds.layers[0].features[0].geometry.clone().unwrap(),
        dimensions: ds.dimensions,
        srid: ds.srid,
    };
    assert_eq!(
        wkb::encode(&g, Dialect::Ewkb, Endian::Little).unwrap(),
        original
    );
}
#[test]
fn golden_f64_xyz_point_v02() {
    verify_exact_binary(
        include_bytes!("fixtures/exact-point-v02.topobuf"),
        include_bytes!("fixtures/exact-point-v02.ewkb"),
    );
}
#[test]
fn golden_f64_xyz_line_v02() {
    verify_exact_binary(
        include_bytes!("fixtures/exact-line-v02.topobuf"),
        include_bytes!("fixtures/exact-line-v02.ewkb"),
    );
}
