use serde_json::{json, Value};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use topobuf::{
    codec::{self, ChunkInput},
    proto,
    spool::Spool,
    *,
};
fn parse(v: Value) -> Dataset {
    geojson::from_value(&v, "test", None, &Limits::default()).unwrap()
}
fn options() -> EncodeOptions {
    EncodeOptions {
        compression: Compression::None,
        ..Default::default()
    }
}
fn adjacent() -> Dataset {
    parse(json!({"type":"FeatureCollection","features":[
     {"type":"Feature","id":1,"properties":{"name":"A","material":"PE"},"geometry":{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]]}},
     {"type":"Feature","id":2,"properties":{"name":"B","material":"PE"},"geometry":{"type":"Polygon","coordinates":[[[1,0],[2,0],[2,1],[1,1],[1,0]]]}}
    ]}))
}
fn raw(ds: &Dataset) -> (proto::DatasetMetadata, proto::Chunk) {
    let o = options();
    let m = codec::metadata(ds, &o).unwrap();
    let inputs: Vec<_> = ds
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| ChunkInput {
            layer_id: i as u32,
            row_start: 0,
            features: &l.features,
        })
        .collect();
    let c = codec::encode_chunk(0, &inputs, &m, &o.limits).unwrap();
    (m, c)
}
#[test]
fn four_compression_codecs() {
    let ds = adjacent();
    for compression in [
        Compression::None,
        Compression::Gzip,
        Compression::Brotli,
        Compression::Zstd,
    ] {
        let o = EncodeOptions {
            compression,
            ..options()
        };
        let b = encode(&ds, &o).unwrap();
        assert_eq!(decode(&b, &o.limits).unwrap(), ds);
    }
}
#[test]
fn shared_boundary_opposite_direction() {
    let ds = adjacent();
    let (m, c) = raw(&ds);
    let l = &c.layers[0];
    let proto::layer::Geometry::Polygons(p) = l.geometry.as_ref().unwrap() else {
        panic!()
    };
    let a = &p.arc_refs[p.ring_offsets[0] as usize..p.ring_offsets[1] as usize];
    let b = &p.arc_refs[p.ring_offsets[1] as usize..p.ring_offsets[2] as usize];
    assert!(a.iter().any(|x| b.contains(&(x ^ 1))));
    assert!(c.arcs.as_ref().unwrap().offsets.len() - 1 < 8);
    assert_eq!(
        codec::decode_chunk(&c, &m, &Limits::default())
            .unwrap()
            .layers[0]
            .features,
        ds.layers[0].features
    );
}
#[test]
fn reversed_lines_share_one_arc() {
    let ds = parse(
        json!({"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[1,0],[2,0]]}},{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[2,0],[1,0],[0,0]]}}]}),
    );
    let (_, c) = raw(&ds);
    assert_eq!(c.arcs.unwrap().offsets.len(), 2);
}
#[test]
fn endpoints_split_existing_vertex() {
    let ds = parse(
        json!({"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[1,0],[2,0]]}},{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[1,0],[1,1]]}}]}),
    );
    let (_, c) = raw(&ds);
    assert_eq!(c.arcs.unwrap().offsets.len(), 4);
}
#[test]
fn crossings_are_not_implicitly_noded() {
    let ds = parse(json!({"type":"MultiLineString","coordinates":[[[0,0],[2,2]],[[0,2],[2,0]]]}));
    let b = encode(&ds, &options()).unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
    let (_, c) = raw(&ds);
    assert_eq!(c.arcs.unwrap().offsets.len(), 3);
}
#[test]
fn null_empty_and_missing_properties_are_distinct() {
    let ds = parse(
        json!({"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":null,"topobuf:geometryType":1},{"type":"Feature","id":"empty","properties":{"x":null},"geometry":{"type":"Point","coordinates":[]}},{"type":"Feature","properties":{"x":"value"},"geometry":{"type":"Point","coordinates":[1,2]}}]}),
    );
    let b = encode(
        &ds,
        &EncodeOptions {
            partition: Partition::Sequential,
            ..options()
        },
    )
    .unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
}
#[test]
fn schema_inferred_across_chunks() {
    let mut ds = parse(json!({"type":"Point","coordinates":[0,0]}));
    ds.schemas.clear();
    let mut a = ds.layers[0].features[0].clone();
    a.properties.insert("v".into(), Value::Null);
    let mut b = a.clone();
    b.properties.insert("v".into(), json!(17));
    ds.layers[0].features = vec![a, b];
    let o = EncodeOptions {
        chunk_features: 1,
        ..options()
    };
    ds.resolve_schemas(&Limits::default()).unwrap();
    let bytes = encode(&ds, &o).unwrap();
    let r = Reader::open(Cursor::new(&bytes), Limits::default()).unwrap();
    assert_eq!(r.metadata().layers[0].properties[0].r#type, 4);
    assert_eq!(decode(&bytes, &o.limits).unwrap(), ds);
}
#[test]
fn uint64_attributes_and_ids() {
    let mut ds = parse(json!({"type":"Point","coordinates":[0,0]}));
    ds.schemas.clear();
    let f = &mut ds.layers[0].features[0];
    f.id = Some(FeatureId::Unsigned(u64::MAX));
    f.properties.insert("id".into(), json!(u64::MAX));
    ds.resolve_schemas(&Limits::default()).unwrap();
    let b = encode(&ds, &options()).unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
}
#[test]
fn negative_int64_attributes_and_ids() {
    let mut ds = parse(json!({"type":"Point","coordinates":[0,0]}));
    ds.schemas.clear();
    let f = &mut ds.layers[0].features[0];
    f.id = Some(FeatureId::Signed(i64::MIN));
    f.properties.insert("id".into(), json!(i64::MIN));
    ds.resolve_schemas(&Limits::default()).unwrap();
    let b = encode(&ds, &options()).unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
}
#[test]
fn lossy_integer_float_promotion_rejected() {
    let mut ds = adjacent();
    ds.schemas.clear();
    ds.layers[0].features[0]
        .properties
        .insert("v".into(), json!(9007199254740993u64));
    ds.layers[0].features[1]
        .properties
        .insert("v".into(), json!(1.5));
    assert!(encode(&ds, &options()).is_err());
}
#[test]
fn int_over_uint64_rejected() {
    let v: Value = serde_json::from_str("18446744073709551616").unwrap();
    let mut ds = adjacent();
    ds.schemas.clear();
    ds.layers[0].features[0].properties.insert("v".into(), v);
    assert!(encode(&ds, &options()).is_err());
}
#[test]
fn mixed_property_types_rejected() {
    let mut ds = adjacent();
    ds.schemas.clear();
    ds.layers[0].features[0]
        .properties
        .insert("v".into(), json!(true));
    ds.layers[0].features[1]
        .properties
        .insert("v".into(), json!("true"));
    assert!(encode(&ds, &options()).is_err());
}
#[test]
fn nested_property_rejected() {
    let mut ds = adjacent();
    ds.schemas.clear();
    ds.layers[0].features[0]
        .properties
        .insert("v".into(), json!({"x":1}));
    assert!(encode(&ds, &options()).is_err());
}
#[test]
fn chunk_rows_and_bbox_query() {
    let ds = adjacent();
    let b = encode(
        &ds,
        &EncodeOptions {
            chunk_features: 1,
            ..options()
        },
    )
    .unwrap();
    let mut r = Reader::open(Cursor::new(&b), Limits::default()).unwrap();
    assert_eq!(r.index().entries.len(), 2);
    let ids = r.query_bbox([1.1, 0.1, 1.9, 0.9]).unwrap();
    assert_eq!(ids, vec![1]);
    let selected = r.read_selected(&ids).unwrap();
    assert_eq!(selected.layers[0].features, ds.layers[0].features[1..]);
    assert_eq!(r.validate().unwrap().features, 2);
}
#[test]
fn partial_selection_rejects_duplicates() {
    let b = encode(&adjacent(), &options()).unwrap();
    let mut r = Reader::open(Cursor::new(&b), Limits::default()).unwrap();
    assert!(r.read_selected(&[0, 0]).is_err());
    assert!(r.query_bbox([2., 0., 1., 1.]).is_err());
}
#[test]
fn write_without_seek() {
    struct Sink(Vec<u8>);
    impl std::io::Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.extend(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let ds = adjacent();
    let s = write_dataset(Sink(vec![]), &ds, &options()).unwrap();
    assert_eq!(decode(&s.0, &Limits::default()).unwrap(), ds);
}
#[test]
fn cross_layer_shared_arcs() {
    let mut ds = adjacent();
    ds.schemas.clear();
    let b = ds.layers[0].features.pop().unwrap();
    ds.layers.push(Layer {
        name: "second".into(),
        geometry_type: 5,
        features: vec![b],
    });
    ds.resolve_schemas(&Limits::default()).unwrap();
    let (m, c) = raw(&ds);
    let mut w = Writer::new(Vec::new(), m, options()).unwrap();
    let inputs: Vec<_> = ds
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| ChunkInput {
            layer_id: i as u32,
            row_start: 0,
            features: &l.features,
        })
        .collect();
    w.write_chunk(&inputs).unwrap();
    let bytes = w.finish().unwrap();
    assert_eq!(decode(&bytes, &Limits::default()).unwrap(), ds);
    assert!(c.arcs.unwrap().offsets.len() - 1 < 8);
}
#[test]
fn empty_dataset_and_layer() {
    for mut ds in [
        Dataset::default(),
        Dataset {
            layers: vec![Layer {
                name: "empty".into(),
                geometry_type: 5,
                features: vec![],
            }],
            ..Default::default()
        },
    ] {
        ds.resolve_schemas(&Limits::default()).unwrap();
        let b = encode(&ds, &options()).unwrap();
        assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
    }
}
#[test]
fn floating_coordinates_bit_exact() {
    let ds = parse(
        json!({"type":"MultiPoint","coordinates":[[-123.123456,31.123456],[12.987654,49.987654]]}),
    );
    let o = EncodeOptions { ..options() };
    let b = encode(&ds, &o).unwrap();
    let decoded = decode(&b, &Limits::default()).unwrap();
    let a = ds.layers[0].features[0].geometry.as_ref().unwrap();
    let d = decoded.layers[0].features[0].geometry.as_ref().unwrap();
    let mut p = vec![];
    a.visit(&mut |c| p.push(*c));
    let mut q = vec![];
    d.visit(&mut |c| q.push(*c));
    for (a, b) in p.iter().zip(q) {
        for i in 0..2 {
            assert_eq!(a[i].to_bits(), b[i].to_bits());
        }
    }
}
#[test]
fn near_vertices_do_not_collapse() {
    let ds = parse(json!({"type":"LineString","coordinates":[[0,0],[0.00001,0]]}));
    assert_eq!(
        decode(&encode(&ds, &options()).unwrap(), &Limits::default()).unwrap(),
        ds
    );
}
#[test]
fn coordinates_have_no_int32_range_limit() {
    let ds = parse(json!({"type":"LineString","coordinates":[[0,0],[10000000000.0,1]]}));
    assert_eq!(
        decode(&encode(&ds, &options()).unwrap(), &Limits::default()).unwrap(),
        ds
    );
}
#[test]
fn coordinate_codec_guards() {
    use topobuf::coordinates::Float64Codec;
    assert!(Float64Codec::new(0).is_err());
    assert!(Float64Codec::new(4).is_err());
    let c = Float64Codec::new(2).unwrap();
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(c.encode(&[v, 0., 0.]).is_err());
        assert!(c.restore(&[v.to_bits(), 0, 0]).is_err());
    }
}
#[test]
fn arc_bits_and_dimensions_guard() {
    let t = proto::ArcTable {
        offsets: vec![0, 4],
        coordinates: vec![f64::NAN.to_bits(), 0, 1, 0],
    };
    assert!(topobuf::coordinates::decoded_arc(&t, 0, 2).is_err());
    assert!(topobuf::coordinates::decoded_arc(&t, 0, 0).is_err());
    assert!(topobuf::coordinates::decoded_arc(&t, usize::MAX, 2).is_err());
}
#[test]
fn geometry_collection_not_silently_flattened() {
    assert!(geojson::from_value(
        &json!({"type":"GeometryCollection","geometries":[]}),
        "test",
        None,
        &Limits::default()
    )
    .is_err());
}
#[test]
fn geojson_requires_known_lonlat_or_explicit_override() {
    let mut ds = adjacent();
    ds.schemas.clear();
    ds.srid = Some(3857);
    assert!(geojson::to_value(&ds, false).is_err());
    assert!(geojson::to_value(&ds, true).is_ok());
}
#[test]
fn mixed_geojson_types_split_layers() {
    let ds = parse(
        json!({"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[0,0]}},{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[0,0],[1,1]]}}]}),
    );
    assert_eq!(ds.layers.len(), 2);
    let b = encode(&ds, &options()).unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
}
#[test]
fn topojson_negative_arc_and_transform() {
    let t = json!({"type":"Topology","transform":{"scale":[0.1,0.1],"translate":[100,20]},"arcs":[[[0,0],[10,0],[0,10]]],"objects":{"roads":{"type":"GeometryCollection","geometries":[{"type":"LineString","arcs":[0]},{"type":"LineString","arcs":[-1]}]}}});
    let ds = topojson::from_slice(
        &serde_json::to_vec(&t).unwrap(),
        Some(4326),
        &Limits::default(),
    )
    .unwrap();
    let b = encode(&ds, &options()).unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
    let t = topojson::to_value(&ds, &options()).unwrap();
    let back =
        topojson::from_slice(&serde_json::to_vec(&t).unwrap(), None, &Limits::default()).unwrap();
    assert_eq!(back.layers, ds.layers);
    assert_eq!(back.srid, ds.srid);
}
#[test]
fn topojson_xyz_z_is_absolute_not_delta() {
    let t = json!({"type":"Topology","transform":{"scale":[1,1],"translate":[10,20]},"arcs":[[[0,0,100],[1,0,110],[1,1,120]]],"objects":{"a":{"type":"LineString","arcs":[0]}}});
    let ds =
        topojson::from_slice(&serde_json::to_vec(&t).unwrap(), None, &Limits::default()).unwrap();
    assert_eq!(ds.dimensions, 3);
    assert_eq!(
        ds.layers[0].features[0].geometry,
        Some(Geometry::LineString(vec![
            [10., 20., 100.],
            [11., 20., 110.],
            [12., 21., 120.]
        ]))
    );
    let t = topojson::to_value(&ds, &options()).unwrap();
    let back =
        topojson::from_slice(&serde_json::to_vec(&t).unwrap(), None, &Limits::default()).unwrap();
    assert_eq!(back.layers, ds.layers);
}
#[test]
fn topojson_unquantized_and_point_transform() {
    let t = json!({"type":"Topology","arcs":[[[10.5,20.5],[11.5,21.5]]],"objects":{"a":{"type":"LineString","arcs":[0]}}});
    assert!(
        topojson::from_slice(&serde_json::to_vec(&t).unwrap(), None, &Limits::default()).is_ok()
    );
    let t = json!({"type":"Topology","transform":{"scale":[0.1,0.1],"translate":[10,20]},"arcs":[],"objects":{"p":{"type":"MultiPoint","coordinates":[[10,10],[20,20]]}}});
    let ds =
        topojson::from_slice(&serde_json::to_vec(&t).unwrap(), None, &Limits::default()).unwrap();
    assert_eq!(
        ds.layers[0].features[0].geometry,
        Some(Geometry::MultiPoint(vec![[11., 21., 0.], [12., 22., 0.]]))
    );
}
#[test]
fn topojson_nested_collection_rejected() {
    let t = json!({"type":"Topology","arcs":[],"objects":{"a":{"type":"GeometryCollection","geometries":[{"type":"GeometryCollection","geometries":[]}]}}});
    assert!(
        topojson::from_slice(&serde_json::to_vec(&t).unwrap(), None, &Limits::default()).is_err()
    );
}
#[test]
fn spool_infers_global_schema_and_writes_chunks() {
    let ds = adjacent();
    let mut s = Spool::new(
        Cursor::new(Vec::new()),
        String::new(),
        None,
        None,
        Limits::default(),
    )
    .unwrap();
    s.set_reference(ds.reference()).unwrap();
    for f in &ds.layers[0].features {
        s.push_feature("test", 5, f.clone(), Some(2), ds.source_srid)
            .unwrap();
    }
    let b = s
        .write_to(
            Vec::new(),
            &EncodeOptions {
                chunk_features: 1,
                ..options()
            },
        )
        .unwrap();
    assert_eq!(decode(&b, &Limits::default()).unwrap(), ds);
}
#[test]
fn spool_disk_budget() {
    let ds = adjacent();
    let mut s = Spool::new(
        Cursor::new(Vec::new()),
        String::new(),
        None,
        ds.srid,
        Limits::default(),
    )
    .unwrap();
    s.set_max_bytes(1);
    assert!(s
        .push_feature(
            "test",
            5,
            ds.layers[0].features[0].clone(),
            Some(2),
            ds.srid
        )
        .is_err());
}
#[test]
fn ndjson_line_budget() {
    let mut c = Cursor::new(b"abcdefgh\n");
    let mut line = vec![];
    assert!(topobuf::spool::read_line_limited(&mut c, 4, &mut line).is_err());
    assert!(line.len() <= 4);
}
#[test]
fn read_all_feature_budget_but_chunk_iteration_allowed() {
    let ds = adjacent();
    let bytes = encode(
        &ds,
        &EncodeOptions {
            chunk_features: 1,
            ..options()
        },
    )
    .unwrap();
    let limits = Limits {
        max_features: 1,
        ..Default::default()
    };
    let mut r = Reader::open(Cursor::new(&bytes), limits).unwrap();
    assert!(r.read_chunk(0).is_ok());
    assert!(r.read_all().is_err());
}
#[test]
fn writer_refuses_incomplete_rows() {
    let ds = adjacent();
    let w = Writer::new(
        Vec::new(),
        codec::metadata(&ds, &options()).unwrap(),
        options(),
    )
    .unwrap();
    assert!(w.finish().is_err());
}
#[test]
fn seek_reader_skips_unrequested_payloads() {
    struct Count {
        c: Cursor<Vec<u8>>,
        n: Arc<AtomicUsize>,
    }
    impl Read for Count {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            let n = self.c.read(b)?;
            self.n.fetch_add(n, Ordering::Relaxed);
            Ok(n)
        }
    }
    impl Seek for Count {
        fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
            self.c.seek(p)
        }
    }
    let mut ds = adjacent();
    ds.schemas.clear();
    ds.layers[0].features[0]
        .properties
        .insert("large".into(), json!("a".repeat(10000)));
    let b = encode(
        &ds,
        &EncodeOptions {
            chunk_features: 1,
            ..options()
        },
    )
    .unwrap();
    let size = b.len();
    let n = Arc::new(AtomicUsize::new(0));
    let mut r = Reader::open(
        Count {
            c: Cursor::new(b),
            n: n.clone(),
        },
        Limits::default(),
    )
    .unwrap();
    r.read_chunk(1).unwrap();
    assert!(n.load(Ordering::Relaxed) < size / 2);
}
