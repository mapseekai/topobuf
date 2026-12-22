use topobuf::{
    Coord, Dimensions, EncodeOptions, Geometry, Limits, decode,
    wkb::{self, Dialect, Endian, WkbGeometry},
};
fn c(x: f64, y: f64, z: f64) -> Coord {
    [x, y, z]
}
fn geometries(z: f64) -> Vec<Geometry> {
    let a = c(0., 0., z);
    let b = c(1., 0., z);
    let d = c(1., 1., z);
    let e = c(0., 1., z);
    let ring = vec![a, b, d, e, a];
    vec![
        Geometry::Point(Some(a)),
        Geometry::MultiPoint(vec![a, b]),
        Geometry::LineString(vec![a, b, d]),
        Geometry::MultiLineString(vec![vec![a, b], vec![], vec![b, d]]),
        Geometry::Polygon(vec![ring.clone()]),
        Geometry::MultiPolygon(vec![vec![ring], vec![]]),
        Geometry::Point(None),
        Geometry::MultiPoint(vec![]),
        Geometry::LineString(vec![]),
        Geometry::MultiLineString(vec![]),
        Geometry::Polygon(vec![]),
        Geometry::MultiPolygon(vec![]),
    ]
}
#[test]
fn golden_little_point() {
    let g = wkb::decode_hex(
        "0101000000000000000000f03f0000000000000040",
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(g.geometry, Geometry::Point(Some(c(1., 2., 0.))));
    assert_eq!(g.srid, None);
    assert_eq!(
        hex::encode(wkb::encode(&g, Dialect::Wkb, Endian::Little).unwrap()),
        "0101000000000000000000f03f0000000000000040"
    );
}
#[test]
fn golden_big_point() {
    let g = wkb::decode_hex(
        "00000000013ff00000000000004000000000000000",
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(g.geometry, Geometry::Point(Some(c(1., 2., 0.))));
    assert_eq!(
        hex::encode(wkb::encode(&g, Dialect::Wkb, Endian::Big).unwrap()),
        "00000000013ff00000000000004000000000000000"
    );
}
#[test]
fn golden_ewkb_srid() {
    let g = wkb::decode_hex(
        "\\x0101000020e6100000000000000000f03f0000000000000040",
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(g.srid, Some(4326));
    assert_eq!(g.dimensions, Dimensions::Xy);
}
#[test]
fn golden_iso_xyz() {
    let g = wkb::decode_hex(
        "01e9030000000000000000f03f00000000000000400000000000000840",
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(g.dimensions, Dimensions::Xyz);
    assert_eq!(g.geometry, Geometry::Point(Some(c(1., 2., 3.))));
}
#[test]
fn golden_ewkb_xyz() {
    let g = wkb::decode_hex(
        "01010000a0e6100000000000000000f03f00000000000000400000000000000840",
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(g.dimensions, Dimensions::Xyz);
    assert_eq!(g.srid, Some(4326));
}
#[test]
fn every_type_endian_dimension_dialect() {
    for dimensions in [Dimensions::Xy, Dimensions::Xyz] {
        for geometry in geometries(if dimensions == Dimensions::Xyz {
            7.
        } else {
            0.
        }) {
            for endian in [Endian::Little, Endian::Big] {
                for dialect in [Dialect::Wkb, Dialect::Ewkb] {
                    let g = WkbGeometry {
                        geometry: geometry.clone(),
                        dimensions,
                        srid: Some(4326),
                    };
                    let bytes = wkb::encode(&g, dialect, endian).unwrap();
                    let decoded = wkb::decode(&bytes, &Limits::default()).unwrap();
                    assert_eq!(decoded.geometry, g.geometry);
                    assert_eq!(decoded.dimensions, dimensions);
                    assert_eq!(
                        decoded.srid,
                        matches!(dialect, Dialect::Ewkb).then_some(4326)
                    );
                }
            }
        }
    }
}
#[test]
fn every_wkb_truncation_rejected() {
    for geometry in geometries(0.) {
        let b = wkb::encode(
            &WkbGeometry {
                geometry,
                dimensions: Dimensions::Xy,
                srid: Some(4326),
            },
            Dialect::Ewkb,
            Endian::Little,
        )
        .unwrap();
        for n in 0..b.len() {
            assert!(
                wkb::decode(&b[..n], &Limits::default()).is_err(),
                "truncation {n}"
            );
        }
    }
}
#[test]
fn point_empty_nan() {
    let g = WkbGeometry {
        geometry: Geometry::Point(None),
        dimensions: Dimensions::Xyz,
        srid: None,
    };
    let b = wkb::encode(&g, Dialect::Wkb, Endian::Little).unwrap();
    assert_eq!(
        wkb::decode(&b, &Limits::default()).unwrap().geometry,
        g.geometry
    );
}
#[test]
fn partial_nan_rejected() {
    let mut b = hex::decode("0101000000000000000000f03f0000000000000040").unwrap();
    b[5..13].copy_from_slice(&f64::NAN.to_le_bytes());
    assert!(wkb::decode(&b, &Limits::default()).is_err());
}
#[test]
fn infinity_rejected() {
    let mut b = hex::decode("0101000000000000000000f03f0000000000000040").unwrap();
    b[5..13].copy_from_slice(&f64::INFINITY.to_le_bytes());
    assert!(wkb::decode(&b, &Limits::default()).is_err());
}
#[test]
fn unsupported_types_rejected() {
    for kind in [
        7u32, 8, 9, 15, 16, 2001, 3001, 0x40000001, 0xc0000001, 0x10000001,
    ] {
        let mut b = vec![1];
        b.extend(kind.to_le_bytes());
        b.extend([0; 64]);
        assert!(wkb::decode(&b, &Limits::default()).is_err(), "kind {kind}");
    }
}
#[test]
fn invalid_endian_and_trailing_rejected() {
    let b = wkb::encode(
        &WkbGeometry {
            geometry: Geometry::Point(Some(c(1., 2., 0.))),
            dimensions: Dimensions::Xy,
            srid: None,
        },
        Dialect::Wkb,
        Endian::Little,
    )
    .unwrap();
    let mut bad = b.clone();
    bad[0] = 2;
    assert!(wkb::decode(&bad, &Limits::default()).is_err());
    let mut bad = b;
    bad.push(0);
    assert!(wkb::decode(&bad, &Limits::default()).is_err());
}
#[test]
fn huge_count_rejected_before_allocation() {
    assert!(wkb::decode(&[1, 2, 0, 0, 0, 255, 255, 255, 255], &Limits::default()).is_err());
}
#[test]
fn multi_children_own_endian_and_parent_srid() {
    let point = WkbGeometry {
        geometry: Geometry::Point(Some(c(1., 2., 0.))),
        dimensions: Dimensions::Xy,
        srid: None,
    };
    let mut b = vec![1];
    b.extend(0x20000004u32.to_le_bytes());
    b.extend(4326u32.to_le_bytes());
    b.extend(2u32.to_le_bytes());
    b.extend(wkb::encode(&point, Dialect::Wkb, Endian::Big).unwrap());
    b.extend(wkb::encode(&point, Dialect::Wkb, Endian::Little).unwrap());
    let g = wkb::decode(&b, &Limits::default()).unwrap();
    assert_eq!(g.srid, Some(4326));
    assert_eq!(g.geometry.coordinate_count(), 2);
}
#[test]
fn multi_srid_conflict_rejected() {
    let mut b = vec![1];
    b.extend(0x20000004u32.to_le_bytes());
    b.extend(4326u32.to_le_bytes());
    b.extend(1u32.to_le_bytes());
    b.extend(
        wkb::encode(
            &WkbGeometry {
                geometry: Geometry::Point(Some(c(1., 2., 0.))),
                dimensions: Dimensions::Xy,
                srid: Some(3857),
            },
            Dialect::Ewkb,
            Endian::Little,
        )
        .unwrap(),
    );
    assert!(wkb::decode(&b, &Limits::default()).is_err());
}
#[test]
fn multi_child_type_rejected() {
    let mut b = vec![1];
    b.extend(4u32.to_le_bytes());
    b.extend(1u32.to_le_bytes());
    b.extend(
        wkb::encode(
            &WkbGeometry {
                geometry: Geometry::LineString(vec![]),
                dimensions: Dimensions::Xy,
                srid: None,
            },
            Dialect::Wkb,
            Endian::Little,
        )
        .unwrap(),
    );
    assert!(wkb::decode(&b, &Limits::default()).is_err());
}
#[test]
fn source_srid_conflict_rejected() {
    let b = wkb::encode(
        &WkbGeometry {
            geometry: Geometry::Point(Some(c(1., 2., 0.))),
            dimensions: Dimensions::Xy,
            srid: Some(3857),
        },
        Dialect::Ewkb,
        Endian::Little,
    )
    .unwrap();
    assert!(wkb::to_topobuf(&b, Some(4326), &EncodeOptions::default()).is_err());
}
#[test]
fn wkb_to_topobuf_roundtrip() {
    for geometry in geometries(7.) {
        let original = WkbGeometry {
            geometry: geometry.clone(),
            dimensions: Dimensions::Xyz,
            srid: Some(4326),
        };
        let wkb = wkb::encode(&original, Dialect::Ewkb, Endian::Little).unwrap();
        let bytes = wkb::to_topobuf(&wkb, None, &EncodeOptions::default()).unwrap();
        let ds = decode(&bytes, &Limits::default()).unwrap();
        assert_eq!(ds.source_srid, Some(4326));
        assert_eq!(ds.srid, None);
        assert_eq!(ds.dimensions, Dimensions::Xyz);
        assert_eq!(ds.layers[0].features[0].geometry.as_ref(), Some(&geometry));
    }
}
