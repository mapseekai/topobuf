use serde_json::json;
use std::{collections::BTreeMap, error::Error, fs, io::BufWriter, path::PathBuf};
use topobuf::{
    Authority, Compression, Dataset, Dimensions, EncodeOptions, Feature, FeatureId, Geometry,
    GeometryKind, IdKind, Layer, LayerDefinition, Partition, encode, proto, write_dataset,
};
fn feature(g: Geometry) -> Feature {
    Feature::new(g)
}
fn layer(name: &str, geometries: Vec<Geometry>) -> Layer {
    Layer {
        name: name.into(),
        geometry_type: geometries[0].kind(),
        features: geometries.into_iter().map(feature).collect(),
    }
}
fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or("tests/browser/fixtures".into()),
    );
    fs::create_dir_all(&path)?;
    let a = [120.12345678901234, -0.0, f64::from_bits(1)];
    let b = [f64::from_bits(a[0].to_bits() + 1), 31.5, -0.0];
    let joint = Dataset {
        name: "joint".into(),
        dimensions: Dimensions::Xyz,
        layers: vec![
            layer("forward", vec![Geometry::LineString(vec![a, b])]),
            layer("reverse", vec![Geometry::LineString(vec![b, a])]),
        ],
        ..Default::default()
    };
    fs::write(
        path.join("joint.topobuf"),
        encode(&joint, &EncodeOptions::default())?,
    )?;
    let c = [121.0, 32.0, 8.0];
    let square = vec![
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 1., 0.],
        [0., 1., 0.],
        [0., 0., -0.],
    ];
    let adjacent = vec![
        [1., 0., 0.],
        [2., 0., 0.],
        [2., 1., 0.],
        [1., 1., 0.],
        [1., 0., 0.],
    ];
    let mut ds = Dataset {
        name: "browser-fixtures".into(),
        dimensions: Dimensions::Xyz,
        srid: Some(4326),
        source_srid: Some(910001),
        authority: Some(Authority {
            name: "EPSG".into(),
            code: "4326".into(),
        }),
        metadata: BTreeMap::from([("origin".into(), "Rust fixtures".into())]),
        layers: vec![
            layer(
                "points",
                vec![Geometry::Point(Some(a)), Geometry::Point(None)],
            ),
            layer(
                "multipoints",
                vec![
                    Geometry::MultiPoint(vec![a, b, a]),
                    Geometry::MultiPoint(vec![]),
                ],
            ),
            layer(
                "lines",
                vec![
                    Geometry::LineString(vec![a, a, b, c]),
                    Geometry::LineString(vec![c, b, a, a]),
                ],
            ),
            layer(
                "multilines",
                vec![Geometry::MultiLineString(vec![
                    vec![a, b],
                    vec![],
                    vec![b, a, a],
                ])],
            ),
            layer(
                "polygons",
                vec![
                    Geometry::Polygon(vec![square.clone()]),
                    Geometry::Polygon(vec![adjacent]),
                ],
            ),
            layer(
                "multipolygons",
                vec![Geometry::MultiPolygon(vec![vec![square], vec![]])],
            ),
            Layer {
                name: "empty-layer".into(),
                geometry_type: GeometryKind::Point,
                features: vec![],
            },
        ],
        ..Default::default()
    };
    ds.layers[0].features.push(Feature {
        id: None,
        geometry: None,
        properties: Default::default(),
    });
    let f = &mut ds.layers[0].features[0];
    f.id = Some(FeatureId::Unsigned(u64::MAX));
    f.properties = BTreeMap::from([
        ("bool".into(), json!(true)),
        ("i32".into(), json!(-123)),
        ("u32".into(), json!(u32::MAX)),
        ("i64".into(), json!(i64::MIN)),
        ("u64".into(), json!(u64::MAX)),
        ("f32".into(), json!(1.5)),
        ("f64".into(), json!(0.1)),
        ("label".into(), json!("station")),
        ("time".into(), json!(1700000000123i64)),
        ("nullable".into(), json!(null)),
    ]);
    ds.schemas.insert(
        "points".into(),
        LayerDefinition {
            id_type: IdKind::Uint64,
            properties: [
                ("bool", 1),
                ("i32", 2),
                ("u32", 3),
                ("i64", 4),
                ("u64", 5),
                ("f32", 6),
                ("f64", 7),
                ("label", 8),
                ("time", 9),
                ("nullable", 8),
            ]
            .iter()
            .map(|(n, t)| proto::PropertySchema {
                name: (*n).into(),
                r#type: *t,
            })
            .collect(),
        },
    );
    let expected:Vec<_>=ds.layers.iter().map(|l|json!({"name":l.name,"type":l.geometry_type,"features":l.features.iter().map(|f| {
        let mut positions:Vec<Vec<String>>=vec![];
        if let Some(g)=&f.geometry {g.visit(&mut |p|positions.push(p.iter().map(|x|format!("{:016x}",x.to_bits())).collect()));}
        json!({"null":f.geometry.is_none(),"bits":positions})
    }).collect::<Vec<_>>()})).collect();
    fs::write(
        path.join("expected.json"),
        serde_json::to_vec_pretty(&expected)?,
    )?;
    for (name, compression) in [
        ("none", Compression::None),
        ("gzip", Compression::Gzip),
        ("brotli", Compression::Brotli),
        ("zstd", Compression::Zstd),
        ("shuffle-zstd", Compression::ShuffleZstd),
    ] {
        let o = EncodeOptions {
            partition: Partition::Sequential,
            compression,
            chunk_features: 2,
            ..Default::default()
        };
        write_dataset(
            BufWriter::new(fs::File::create(path.join(format!("{name}.topobuf")))?),
            &ds,
            &o,
        )?;
    }
    let empty = Dataset {
        name: "empty-xyz".into(),
        dimensions: Dimensions::Xyz,
        layers: vec![Layer {
            name: "empty".into(),
            geometry_type: GeometryKind::Polygon,
            features: vec![],
        }],
        ..Default::default()
    };
    fs::write(
        path.join("empty.topobuf"),
        encode(&empty, &EncodeOptions::default())?,
    )?;
    let xy = Dataset {
        name: "xy-line".into(),
        srid: Some(4326),
        layers: vec![layer(
            "xy",
            vec![Geometry::LineString(vec![
                [0.1, -0.0, 0.0],
                [f64::from_bits(0.1f64.to_bits() + 1), f64::from_bits(1), 0.0],
            ])],
        )],
        ..Default::default()
    };
    fs::write(
        path.join("xy.topobuf"),
        encode(&xy, &EncodeOptions::default())?,
    )?;
    println!("Browser fixtures: {}", path.display());
    Ok(())
}
