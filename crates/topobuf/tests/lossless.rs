#![expect(
    clippy::unwrap_used,
    reason = "integration test helpers panic on unexpected errors"
)]
use std::io::Cursor;
use topobuf::{
    BitCoord, Compression, Dataset, Dimensions, EncodeOptions, Feature, FeatureId, Geometry, Layer,
    Limits, Partition, Reader,
    codec::{self, ChunkInput},
    decode, encode,
    geojson::{self, CrsOutput},
    proto, sort_dataset,
    spool::{Spool, SpoolOptions},
    topojson,
    wkb::{self, Dialect, Endian, WkbGeometry},
};
fn dataset(g: Geometry, dimensions: Dimensions) -> Dataset {
    Dataset {
        name: "exact".into(),
        dimensions,
        srid: Some(3857),
        layers: vec![Layer {
            name: "exact".into(),
            geometry_type: g.kind(),
            features: vec![Feature {
                geometry: Some(g),
                id: None,
                properties: Default::default(),
            }],
        }],
        ..Default::default()
    }
}
fn bits(g: &Geometry) -> Geometry<BitCoord> {
    g.try_map(&mut |p| Ok(p.map(f64::to_bits))).unwrap()
}
fn assert_exact(a: &Dataset, b: &Dataset) {
    assert_eq!(a.dimensions, b.dimensions);
    assert_eq!(a.srid, b.srid);
    assert_eq!(a.layers.len(), b.layers.len());
    for (a, b) in a.layers.iter().zip(&b.layers) {
        assert_eq!(a.geometry_type, b.geometry_type);
        assert_eq!(a.features.len(), b.features.len());
        for (a, b) in a.features.iter().zip(&b.features) {
            assert_eq!(a.geometry.as_ref().map(bits), b.geometry.as_ref().map(bits));
            assert_eq!(a.properties, b.properties);
            assert_eq!(a.id, b.id);
        }
    }
}
fn codecs() -> [Compression; 5] {
    [
        Compression::None,
        Compression::Gzip,
        Compression::Brotli,
        Compression::Zstd,
        Compression::ShuffleZstd,
    ]
}
fn roundtrip(ds: &Dataset) {
    for compression in codecs() {
        let opts = EncodeOptions {
            compression,
            ..Default::default()
        };
        let bytes = encode(ds, &opts).unwrap();
        assert_eq!(&bytes[4..6], &[0, 2]);
        let back = decode(&bytes, &Limits::default()).unwrap();
        assert_exact(ds, &back);
    }
}
fn values() -> Vec<f64> {
    vec![
        0.,
        -0.,
        0.1,
        -0.1,
        f64::from_bits(0.1f64.to_bits() + 1),
        f64::from_bits(1),
        f64::from_bits(0x8000_0000_0000_0001),
        f64::MIN_POSITIVE,
        -f64::MIN_POSITIVE,
        f64::MAX,
        f64::MIN,
        120.12345678901234,
        -45.98765432109876,
        20_037_508.342789244,
        9_007_199_254_740_992.,
        f64::from_bits(0x0010_0000_0000_0001),
    ]
}
#[test]
fn extreme_finite_values_all_axes_all_codecs() {
    let v = values();
    for dimensions in [Dimensions::Xy, Dimensions::Xyz] {
        let points = (0..v.len())
            .map(|i| {
                [
                    v[i],
                    v[(i + 3) % v.len()],
                    if dimensions == Dimensions::Xyz {
                        v[(i + 7) % v.len()]
                    } else {
                        0.
                    },
                ]
            })
            .collect();
        roundtrip(&dataset(Geometry::MultiPoint(points), dimensions));
    }
}
#[test]
fn random_finite_patterns_all_codecs() {
    let mut state = 0x7abc_1255_e849_42d1u64;
    let mut next = || loop {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let v = f64::from_bits(state);
        if v.is_finite() {
            break v;
        }
    };
    let points = (0..20_000).map(|_| [next(), next(), next()]).collect();
    roundtrip(&dataset(Geometry::MultiPoint(points), Dimensions::Xyz));
}
#[test]
fn repeated_vertices_and_zero_length_segments_preserved() {
    let a = [0.1, -0., 0.];
    let b = [0.1f64.next_up(), 0., 0.];
    roundtrip(&dataset(
        Geometry::LineString(vec![a, a, a, b, b, a, a]),
        Dimensions::Xy,
    ));
    roundtrip(&dataset(Geometry::LineString(vec![a, a]), Dimensions::Xy));
    roundtrip(&dataset(
        Geometry::Polygon(vec![vec![a, a, b, [1., 2., 0.], a, a]]),
        Dimensions::Xy,
    ));
}
#[test]
fn all_geometry_types_wkb_ewkb_endian_xyz_bit_exact() {
    for dimensions in [Dimensions::Xy, Dimensions::Xyz] {
        let z = if dimensions == Dimensions::Xyz {
            -0.
        } else {
            0.
        };
        let a = [120.12345678901234, -0., z];
        let b = [120.12345678901235, 1.23456789012345, z];
        let c = [
            121.,
            2.,
            if dimensions == Dimensions::Xyz {
                f64::from_bits(1)
            } else {
                0.
            },
        ];
        let ring = vec![a, a, b, c, a];
        let geoms = vec![
            Geometry::Point(Some(a)),
            Geometry::MultiPoint(vec![a, b, a]),
            Geometry::LineString(vec![a, a, b, c]),
            Geometry::MultiLineString(vec![vec![a, b], vec![], vec![b, a, a]]),
            Geometry::Polygon(vec![ring.clone()]),
            Geometry::MultiPolygon(vec![vec![ring], vec![]]),
        ];
        for g in geoms {
            for dialect in [Dialect::Wkb, Dialect::Ewkb] {
                for endian in [Endian::Little, Endian::Big] {
                    let original = WkbGeometry {
                        geometry: g.clone(),
                        dimensions,
                        srid: Some(3857),
                    };
                    let bytes = wkb::encode(&original, dialect, endian).unwrap();
                    let encoded =
                        wkb::to_topobuf(&bytes, Some(3857), &EncodeOptions::default()).unwrap();
                    let restored = decode(&encoded, &Limits::default()).unwrap();
                    let back = WkbGeometry {
                        geometry: restored.layers[0].features[0].geometry.clone().unwrap(),
                        dimensions: restored.dimensions,
                        srid: restored.reference().ewkb_srid(),
                    };
                    assert_eq!(bits(&g), bits(&back.geometry));
                    assert_eq!(bytes, wkb::encode(&back, dialect, endian).unwrap());
                }
            }
        }
    }
}
fn raw(ds: &Dataset) -> (proto::DatasetMetadata, proto::Chunk) {
    let o = EncodeOptions::default();
    let m = codec::metadata(ds, &o).unwrap();
    let inputs = ds
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| ChunkInput {
            layer_id: i as u32,
            row_start: 0,
            features: &l.features,
        })
        .collect::<Vec<_>>();
    let c = codec::encode_chunk(0, &inputs, &m, &o.limits).unwrap();
    (m, c)
}
#[test]
fn exactly_reversed_paths_share_bits_without_loss() {
    let p = vec![[0.1, -0., 0.], [0.1f64.next_up(), 2., 0.], [3., 4., 0.]];
    let mut ds = dataset(Geometry::LineString(p.clone()), Dimensions::Xy);
    ds.layers[0].features.push(Feature {
        geometry: Some(Geometry::LineString(p.into_iter().rev().collect())),
        id: None,
        properties: Default::default(),
    });
    let (_, c) = raw(&ds);
    assert_eq!(c.arcs.as_ref().unwrap().offsets.len(), 2);
    roundtrip(&ds);
}
#[test]
fn signed_zeros_and_one_ulp_paths_never_merge() {
    let paths = vec![
        vec![[-0., 1., 0.], [2., 3., 0.]],
        vec![[0., 1., 0.], [2., 3., 0.]],
        vec![[0.1, 1., 0.], [2., 3., 0.]],
        vec![[0.1f64.next_up(), 1., 0.], [2., 3., 0.]],
    ];
    let mut ds = dataset(Geometry::LineString(paths[0].clone()), Dimensions::Xy);
    ds.layers[0].features = paths
        .into_iter()
        .map(|p| Feature {
            geometry: Some(Geometry::LineString(p)),
            id: None,
            properties: Default::default(),
        })
        .collect();
    let (_, c) = raw(&ds);
    assert_eq!(c.arcs.as_ref().unwrap().offsets.len(), 5);
    roundtrip(&ds);
}
#[test]
fn signed_zero_polygon_closure_retains_both_endpoints() {
    roundtrip(&dataset(
        Geometry::Polygon(vec![vec![
            [-0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 0.],
        ]]),
        Dimensions::Xy,
    ));
}
#[test]
fn disk_spool_preserves_binary_geometry_bits() {
    let ds = dataset(
        Geometry::LineString(vec![
            [0.1, -0., f64::from_bits(1)],
            [0.1f64.next_up(), 1., -0.],
        ]),
        Dimensions::Xyz,
    );
    let w = WkbGeometry {
        geometry: ds.layers[0].features[0].geometry.clone().unwrap(),
        dimensions: Dimensions::Xyz,
        srid: Some(3857),
    };
    let binary = wkb::encode(&w, Dialect::Ewkb, Endian::Big).unwrap();
    let mut spool = Spool::new(
        Cursor::new(Vec::new()),
        SpoolOptions {
            name: "exact".into(),
            dimensions: Some(Dimensions::Xyz),
            srid: Some(3857),
            ..Default::default()
        },
    )
    .unwrap();
    spool.set_reference(ds.reference()).unwrap();
    spool
        .push_wkb("exact", Some(&binary), None, Default::default(), None)
        .unwrap();
    let encoded = spool
        .write_to(Vec::new(), &EncodeOptions::default())
        .unwrap();
    assert_exact(&ds, &decode(&encoded, &Limits::default()).unwrap());
}
#[test]
fn exported_topojson_has_no_quantization_transform() {
    let ds = dataset(
        Geometry::LineString(vec![
            [0.1, -0., 0.],
            [0.1f64.next_up(), 2.345678901234567, 0.],
        ]),
        Dimensions::Xy,
    );
    let value = topojson::to_value(&ds, &EncodeOptions::default()).unwrap();
    assert!(value.get("transform").is_none());
    let text = serde_json::to_vec(&value).unwrap();
    let back = topojson::from_slice(&text, None, &Limits::default()).unwrap();
    assert_exact(&ds, &back);
}
#[test]
fn geojson_text_roundtrip_preserves_finite_binary64() {
    let ds = dataset(
        Geometry::MultiPoint(values().into_iter().map(|x| [x, -0., 0.]).collect()),
        Dimensions::Xy,
    );
    let text = serde_json::to_vec(&geojson::to_value(&ds, CrsOutput::Native).unwrap()).unwrap();
    let back = geojson::from_slice(&text, "exact", None, &Limits::default()).unwrap();
    assert_exact(&ds, &back);
}
#[test]
fn near_coordinates_chunk_query_uses_exact_bounds() {
    let x = 0.1f64;
    let next = x.next_up();
    let mut ds = dataset(Geometry::Point(Some([x, 0., 0.])), Dimensions::Xy);
    ds.layers[0].features.push(Feature {
        geometry: Some(Geometry::Point(Some([next, 0., 0.]))),
        id: None,
        properties: Default::default(),
    });
    let bytes = encode(
        &ds,
        &EncodeOptions {
            chunk_features: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let r = Reader::open(Cursor::new(&bytes), Limits::default()).unwrap();
    assert_eq!(r.query_bbox([x, 0., x, 0.]).unwrap(), vec![0]);
    assert_eq!(r.query_bbox([next, 0., next, 0.]).unwrap(), vec![1]);
}
#[test]
fn coordinate_encoding_is_required() {
    let ds = dataset(Geometry::Point(Some([1., 2., 0.])), Dimensions::Xy);
    let (mut m, c) = raw(&ds);
    for mode in [0, 2, 255] {
        m.coordinate_encoding = mode;
        assert!(codec::validate_metadata(&m, &Limits::default()).is_err());
        assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
    }
}
#[test]
fn corrupt_nonfinite_coordinate_bits_rejected() {
    let ds = dataset(
        Geometry::LineString(vec![[1., 2., 0.], [3., 4., 0.]]),
        Dimensions::Xy,
    );
    let (m, c) = raw(&ds);
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut c = c.clone();
        c.arcs.as_mut().unwrap().coordinates[0] = v.to_bits();
        assert!(codec::decode_chunk(&c, &m, &Limits::default()).is_err());
    }
}
#[test]
fn malformed_float_bbox_rejected_without_panic() {
    let ds = dataset(
        Geometry::LineString(vec![[1., 2., 0.], [3., 4., 0.]]),
        Dimensions::Xy,
    );
    let (m, c) = raw(&ds);
    for bbox in [
        proto::BoundingBox {
            min: vec![f64::NAN, 0.],
            max: vec![1., 1.],
        },
        proto::BoundingBox {
            min: vec![0.],
            max: vec![],
        },
    ] {
        let mut bad = c.clone();
        bad.layers[0].bbox = Some(bbox);
        assert!(codec::decode_chunk(&bad, &m, &Limits::default()).is_err());
    }
}

#[test]
fn spatial_order_and_multilevel_query_preserve_features() {
    let mut ds = dataset(Geometry::Point(None), Dimensions::Xyz);
    let rows = &mut ds.layers[0].features;
    for i in (0..530u64).rev() {
        let mut f = Feature::new(Geometry::Point(Some([
            (i % 29) as f64,
            (i / 29) as f64,
            -0.,
        ])));
        f.id = Some(FeatureId::Unsigned(i));
        f.properties.insert("key".into(), i.into());
        rows.push(f);
    }
    sort_dataset(&mut ds);
    let rows = &ds.layers[0].features;
    assert_eq!(rows[0].id, Some(FeatureId::Unsigned(0)));
    assert_eq!(rows.last().unwrap().geometry, Some(Geometry::Point(None)));
    for f in &rows[..530] {
        let i = f.properties["key"].as_u64().unwrap();
        assert_eq!(f.id, Some(FeatureId::Unsigned(i)));
        assert_eq!(
            f.geometry,
            Some(Geometry::Point(Some([
                (i % 29) as f64,
                (i / 29) as f64,
                -0.
            ])))
        );
    }
    let bytes = encode(
        &ds,
        &EncodeOptions {
            compression: Compression::ShuffleZstd,
            chunk_features: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_exact(&ds, &decode(&bytes, &Limits::default()).unwrap());
    let r = Reader::open(Cursor::new(bytes), Limits::default()).unwrap();
    for x in -3..33 {
        let x = x as f64;
        let linear: Vec<_> = r
            .index()
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let b = e.bbox.as_ref()?;
                (b.min[0] <= x + 2. && b.max[0] >= x && b.min[1] <= 10. && b.max[1] >= 2.)
                    .then_some(i)
            })
            .collect();
        assert_eq!(r.query_bbox([x, 2., x + 2., 10.]).unwrap(), linear);
    }
}

#[test]
fn shuffle_tiles_and_crc_cover_original_words() {
    let ds = dataset(
        Geometry::MultiPoint(
            (0..2049)
                .map(|i| [i as f64, -0., f64::from_bits(i)])
                .collect(),
        ),
        Dimensions::Xyz,
    );
    let mut bytes = encode(
        &ds,
        &EncodeOptions {
            compression: Compression::ShuffleZstd,
            ..Default::default()
        },
    )
    .unwrap();
    assert_exact(&ds, &decode(&bytes, &Limits::default()).unwrap());
    let r = Reader::open(Cursor::new(&bytes), Limits::default()).unwrap();
    let offset = r.index().entries[0].offset as usize;
    assert_eq!(bytes[offset + 4], 4);
    bytes[offset + 4] = 3;
    assert!(
        decode(&bytes, &Limits::default())
            .unwrap_err()
            .to_string()
            .contains("CRC32C")
    );
}

#[test]
fn auto_zstd_uses_smaller_frame_and_never_writes_policy_id() {
    let mut ds = dataset(Geometry::Point(None), Dimensions::Xy);
    let rows = &mut ds.layers[0].features;
    rows.clear();
    for i in 0..2048 {
        let x = if i < 1024 {
            (i % 3) as f64
        } else {
            120. + (i as f64 * 0.001)
        };
        rows.push(Feature::new(Geometry::Point(Some([x, x + 0.5, 0.]))));
    }
    let frames = |compression| {
        let bytes = encode(
            &ds,
            &EncodeOptions {
                compression,
                partition: topobuf::Partition::Sequential,
                chunk_features: 1024,
                ..Default::default()
            },
        )
        .unwrap();
        assert_exact(&ds, &decode(&bytes, &Limits::default()).unwrap());
        let r = Reader::open(Cursor::new(&bytes), Limits::default()).unwrap();
        r.index()
            .entries
            .iter()
            .map(|e| (e.length, bytes[e.offset as usize + 4]))
            .collect::<Vec<_>>()
    };
    let plain = frames(Compression::Zstd);
    let split = frames(Compression::ShuffleZstd);
    let auto = frames(Compression::AutoZstd);
    assert_eq!(auto, vec![plain[0].min(split[0]), plain[1].min(split[1])]);
    assert_eq!((auto[0].1, auto[1].1), (3, 4));
    assert!(Compression::try_from(255).is_err());
}

#[test]
fn partition_modes_share_reversed_xyz_only_in_joint_chunks() {
    assert_eq!(EncodeOptions::default().partition, Partition::Spatial);
    let mut ds = dataset(Geometry::LineString(vec![]), Dimensions::Xyz);
    ds.layers[0].features.clear();
    let mut second = ds.layers[0].clone();
    second.name = "reverse".into();
    ds.layers.push(second);
    for (layer, l) in ds.layers.iter_mut().enumerate() {
        for i in [3, 0, 2, 1] {
            let x = i as f64;
            let mut path = vec![
                [x, -0., f64::from_bits(1)],
                [x + 0.125, 0.1, 1.0f64.next_up()],
            ];
            if layer == 1 {
                path.reverse();
            }
            let mut f = Feature::new(Geometry::LineString(path));
            f.id = Some(FeatureId::Unsigned(i));
            f.properties
                .insert("value".into(), serde_json::json!(layer * 10 + i as usize));
            l.features.push(f);
        }
    }
    for partition in [Partition::Spatial, Partition::Layer, Partition::Sequential] {
        let o = EncodeOptions {
            partition,
            chunk_features: 3,
            chunk_coordinates: 4,
            ..Default::default()
        };
        let mut spool = Spool::new(
            Cursor::new(vec![]),
            SpoolOptions {
                name: ds.name.clone(),
                dimensions: Some(Dimensions::Xyz),
                srid: ds.srid,
                ..Default::default()
            },
        )
        .unwrap();
        spool.set_reference(ds.reference()).unwrap();
        for i in 0..4 {
            for l in &ds.layers {
                spool
                    .push_feature(
                        &l.name,
                        l.geometry_type,
                        l.features[i].clone(),
                        Some(Dimensions::Xyz),
                        ds.srid,
                    )
                    .unwrap();
            }
        }
        let mut expected = ds.clone();
        if partition != Partition::Sequential {
            sort_dataset(&mut expected);
        }
        for bytes in [
            encode(&ds, &o).unwrap(),
            spool.write_to(vec![], &o).unwrap(),
        ] {
            assert_exact(&expected, &decode(&bytes, &Limits::default()).unwrap());
            let mut reader = Reader::open(Cursor::new(bytes), Limits::default()).unwrap();
            assert_eq!(reader.index().entries.len(), 4);
            for i in 0..4 {
                let c = reader.read_chunk_proto(i).unwrap();
                let joint = partition == Partition::Spatial;
                assert_eq!(c.layers.len(), if joint { 2 } else { 1 });
                assert_eq!(c.arcs.unwrap().offsets.len() - 1, if joint { 1 } else { 2 });
                for l in c.layers {
                    assert_eq!(
                        l.row_start,
                        if joint { i as u64 } else { (i % 2 * 2) as u64 }
                    );
                }
            }
        }
    }
}
