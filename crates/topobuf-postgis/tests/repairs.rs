#![expect(
    clippy::unwrap_used,
    reason = "integration test helpers panic on unexpected errors"
)]
use postgres::{Client, NoTls};
use topobuf::{EncodeOptions, Limits, decode};
use topobuf_postgis::ExportOptions;

fn client() -> Client {
    Client::connect(
        &std::env::var("TOPOBUF_TEST_DATABASE_URL").expect("explicit disposable database required"),
        NoTls,
    )
    .unwrap()
}
fn table(name: &str) -> topobuf::Dataset {
    let settings = ExportOptions::table(
        "public".into(),
        name.into(),
        "geom".into(),
        Some("id".into()),
    )
    .with_allow_plaintext(true);
    let bytes = topobuf_postgis::export(
        &std::env::var("TOPOBUF_TEST_DATABASE_URL").unwrap(),
        &settings,
        Vec::new(),
        &EncodeOptions::default(),
    )
    .unwrap();
    decode(&bytes, &Limits::default()).unwrap()
}
#[test]
#[ignore = "requires explicit disposable PostGIS database"]
fn numeric_domains_keep_exact_decimal_strings() {
    let mut c = client();
    c.batch_execute("CREATE DOMAIN repair_amount AS numeric(30,8); CREATE DOMAIN repair_nested_amount AS repair_amount; CREATE TABLE repair_numeric (id bigint,plain numeric(30,8),custom repair_nested_amount,geom geometry(Point,4326)); INSERT INTO repair_numeric VALUES(1,12345678901234567890.12345678,12345678901234567890.12345678,ST_SetSRID(ST_MakePoint(1,2),4326));").unwrap();
    let ds = table("repair_numeric");
    let p = &ds.layers[0].features[0].properties;
    assert_eq!(p["plain"].as_str(), Some("12345678901234567890.12345678"));
    assert_eq!(p["custom"], p["plain"]);
    assert!(
        ds.schemas
            .values()
            .next()
            .unwrap()
            .properties
            .iter()
            .all(|p| p.r#type == 8)
    );
}
#[test]
#[ignore = "requires explicit disposable PostGIS database"]
fn empty_and_null_xyz_tables_keep_schema() {
    let mut c = client();
    c.batch_execute("CREATE TABLE repair_empty (id bigint,n bigint,geom geometry(PointZ,4326)); CREATE TABLE repair_null (LIKE repair_empty); INSERT INTO repair_null VALUES(1,NULL,NULL);").unwrap();
    for name in ["repair_empty", "repair_null"] {
        let ds = table(name);
        assert_eq!(ds.dimensions, topobuf::Dimensions::Xyz);
        assert_eq!(ds.srid, Some(4326));
        assert_eq!(ds.layers.len(), 1);
        assert_eq!(ds.schemas.values().next().unwrap().properties[0].r#type, 4);
        assert_eq!(
            ds.schemas.values().next().unwrap().id_type,
            topobuf::IdKind::Int64
        );
        if name == "repair_empty" {
            assert_eq!(ds.feature_count(), 0);
        } else {
            assert!(ds.layers[0].features[0].geometry.is_none());
        }
    }
}
#[test]
#[ignore = "requires explicit disposable PostGIS database"]
fn database_local_srid_and_real_authority_are_distinct() {
    let mut c = client();
    c.batch_execute("INSERT INTO spatial_ref_sys(srid,auth_name,auth_srid,srtext,proj4text) SELECT 910001,'EPSG',4326,srtext,proj4text FROM spatial_ref_sys WHERE srid=4326; CREATE TABLE repair_crs(id bigint,geom geometry(Point,910001)); INSERT INTO repair_crs VALUES(1,ST_SetSRID(ST_MakePoint(1.23456789012345,2),910001));").unwrap();
    let ds = table("repair_crs");
    assert_eq!(ds.source_srid, Some(910001));
    assert_eq!(ds.srid, Some(4326));
    assert_eq!(ds.reference().ewkb_srid(), Some(910001));
    let g = ds.layers[0].features[0].geometry.as_ref().unwrap();
    let out = topobuf::wkb::encode_ref(
        g,
        topobuf::Dimensions::Xy,
        ds.reference().ewkb_srid(),
        topobuf::wkb::Dialect::Ewkb,
        topobuf::wkb::Endian::Little,
    )
    .unwrap();
    let original: Vec<u8> = c
        .query_one("SELECT ST_AsEWKB(geom,'NDR') FROM repair_crs", &[])
        .unwrap()
        .get(0);
    assert_eq!(out, original);
}
