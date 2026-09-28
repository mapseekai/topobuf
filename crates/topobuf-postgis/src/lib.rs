//! Read-only, snapshot-consistent PostGIS export through an EWKB cursor.
#![forbid(unsafe_code)]
mod catalog;
use anyhow::{bail, ensure, Context, Result};
use postgres::{config::SslMode, types::Type, Client, Config, IsolationLevel};
use serde_json::Value;
use std::{collections::BTreeMap, io::Write};
use topobuf::{spool::Spool, EncodeOptions, FeatureId};

pub enum Source {
    Table {
        schema: String,
        table: String,
        geometry: String,
        id: Option<String>,
    },
    /// Must return `wkb bytea`; optional `id json/jsonb` and `properties json/jsonb`.
    Query(String),
}
pub struct ExportOptions {
    pub source: Source,
    pub layer: String,
    pub srid: Option<u32>,
    pub dimensions: Option<u32>,
    pub null_geometry_type: Option<i32>,
    pub batch_size: usize,
    pub allow_plaintext: bool,
    pub statement_timeout_ms: u64,
    pub max_spool_bytes: u64,
}
impl ExportOptions {
    pub fn query(sql: String) -> Self {
        Self {
            source: Source::Query(sql),
            layer: "default".into(),
            srid: None,
            dimensions: None,
            null_geometry_type: None,
            batch_size: 1000,
            allow_plaintext: false,
            statement_timeout_ms: 300_000,
            max_spool_bytes: 16 * 1024 * 1024 * 1024,
        }
    }
}

fn identifier(s: &str) -> Result<String> {
    ensure!(
        !s.is_empty() && !s.contains('\0'),
        "empty/NUL SQL identifier"
    );
    Ok(format!("\"{}\"", s.replace('"', "\"\"")))
}

pub fn export<W: Write>(
    database_url: &str,
    settings: &ExportOptions,
    output: W,
    encoding: &EncodeOptions,
) -> Result<W> {
    let mut config: Config = database_url
        .parse()
        .context("invalid PostgreSQL connection configuration (DSN omitted)")?;
    config.ssl_mode(if settings.allow_plaintext {
        SslMode::Disable
    } else {
        SslMode::Require
    });
    let tls = native_tls::TlsConnector::builder().build()?;
    let mut client = config
        .connect(postgres_native_tls::MakeTlsConnector::new(tls))
        .context("PostgreSQL connection failed (DSN omitted)")?;
    export_from_client(&mut client, settings, output, encoding)
}

/// The supplied client determines TLS policy. The transaction remains READ ONLY.
pub fn export_from_client<W: Write>(
    client: &mut Client,
    settings: &ExportOptions,
    output: W,
    encoding: &EncodeOptions,
) -> Result<W> {
    ensure!(
        (1..=100_000).contains(&settings.batch_size),
        "batch-size must be 1..=100000"
    );
    let mut temporary = tempfile::tempfile()?;
    let mut spool = Spool::new(
        &mut temporary,
        settings.layer.clone(),
        settings.dimensions,
        settings.srid,
        encoding.limits.clone(),
    )?;
    spool.set_max_bytes(settings.max_spool_bytes);
    let mut tx = client
        .build_transaction()
        .read_only(true)
        .isolation_level(IsolationLevel::RepeatableRead)
        .start()?;
    tx.batch_execute(&format!(
        "SET LOCAL statement_timeout = '{}ms'; SET LOCAL lock_timeout = '5000ms'",
        settings.statement_timeout_ms
    ))?;
    let mut null_kind = settings.null_geometry_type;
    if let Some(srid) = settings.srid {
        spool.set_reference(catalog::reference(&mut tx, srid)?)?;
    }
    let sql = match &settings.source {
        Source::Query(sql) => sql.clone(),
        Source::Table {
            schema,
            table,
            geometry,
            id,
        } => {
            let info = catalog::describe(&mut tx, schema, table, geometry, id)?;
            if let (Some(a), Some(b)) = (null_kind, info.kind) {
                ensure!(a == b, "geometry-type hint conflicts with table definition");
            }
            null_kind = null_kind.or(info.kind);
            if let Some(srid) = info.source_srid {
                spool.set_reference(catalog::reference(&mut tx, srid)?)?;
            }
            if let Some(kind) = null_kind {
                let name = format!("{}/{}", settings.layer, topobuf::model::kind_name(kind)?);
                let mut context = topobuf::Dataset {
                    dimensions: info.dimensions.or(settings.dimensions).unwrap_or(2),
                    ..Default::default()
                };
                context.set_reference(spool.reference().clone())?;
                context.layers.push(topobuf::Layer {
                    name: name.clone(),
                    geometry_type: kind,
                    features: vec![],
                });
                if let Some(definition) = info.definition {
                    context.schemas.insert(name, definition);
                }
                spool.observe_context(&context, info.dimensions.or(settings.dimensions))?;
            }
            info.sql
        }
    };
    let statement = tx
        .prepare(&sql)
        .context("could not prepare read-only export query")?;
    let columns = statement.columns();
    let wkb_index = columns
        .iter()
        .position(|c| c.name() == "wkb")
        .context("query must return a bytea column named wkb")?;
    ensure!(
        *columns[wkb_index].type_() == Type::BYTEA,
        "wkb column must be bytea; use ST_AsEWKB or ST_AsBinary"
    );
    let id_index = columns.iter().position(|c| c.name() == "id");
    let properties_index = columns.iter().position(|c| c.name() == "properties");
    for index in [id_index, properties_index].into_iter().flatten() {
        ensure!(
            *columns[index].type_() == Type::JSONB || *columns[index].type_() == Type::JSON,
            "id/properties columns must be json or jsonb"
        );
    }
    let portal = tx.bind(&statement, &[])?;
    loop {
        let rows = tx.query_portal(&portal, settings.batch_size as i32)?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            let wkb: Option<Vec<u8>> = row.try_get(wkb_index)?;
            if let Some(bytes) = &wkb {
                let parsed = topobuf::wkb::decode(bytes, &encoding.limits)?;
                if let Some(srid) = parsed.srid {
                    if spool.reference().source_srid.is_none() {
                        spool.set_reference(catalog::reference(&mut tx, srid)?)?;
                    }
                }
            }
            let id: Option<Value> = id_index.map(|i| row.try_get(i)).transpose()?.flatten();
            let id = FeatureId::from_json(id.as_ref().unwrap_or(&Value::Null))?;
            let values: Option<Value> = properties_index
                .map(|i| row.try_get(i))
                .transpose()?
                .flatten();
            let properties = match values {
                None | Some(Value::Null) => BTreeMap::new(),
                Some(Value::Object(p)) => p.into_iter().collect(),
                _ => bail!("properties must be a JSON object"),
            };
            let number = spool.rows() + 1;
            spool
                .push_wkb(&settings.layer, wkb.as_deref(), id, properties, null_kind)
                .with_context(|| format!("source row {number}"))?;
        }
    }
    // Release the snapshot before CPU-heavy topology building and compression.
    tx.commit()?;
    spool.write_to(output, encoding)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_identifiers() {
        assert_eq!(
            identifier("a\"b; DROP TABLE x").unwrap(),
            "\"a\"\"b; DROP TABLE x\""
        );
    }
    #[test]
    fn rejects_nul_identifier() {
        assert!(identifier("bad\0column").is_err());
    }

    #[test]
    #[ignore = "requires explicit TOPOBUF_TEST_DATABASE_URL pointing to a disposable PostGIS database"]
    fn live_postgis_cursor_roundtrip() {
        let url = std::env::var("TOPOBUF_TEST_DATABASE_URL").expect("test DSN is required");
        let mut settings = ExportOptions::query("SELECT ST_AsEWKB(g) AS wkb, to_jsonb(id) AS id, jsonb_build_object('name','parcel-'||id,'nullable',NULL,'n',id*10) AS properties FROM (VALUES (1,ST_GeomFromText('POLYGON((0 0,1 0,1 1,0 1,0 0))',4326)), (2,ST_GeomFromText('POLYGON((1 0,2 0,2 1,1 1,1 0))',4326)), (3,NULL::geometry)) AS v(id,g) ORDER BY id".to_string());
        settings.allow_plaintext = true;
        settings.batch_size = 1;
        settings.null_geometry_type = Some(5);
        let options = EncodeOptions {
            ..Default::default()
        };
        let bytes = export(&url, &settings, Vec::new(), &options).unwrap();
        let ds = topobuf::decode(&bytes, &options.limits).unwrap();
        assert_eq!(ds.srid, Some(4326));
        assert_eq!(ds.feature_count(), 3);
        assert!(ds.layers[0].features[2].geometry.is_none());
        assert_eq!(ds.layers[0].features[0].properties["n"], 10);
    }

    #[test]
    #[ignore = "requires explicit TOPOBUF_TEST_DATABASE_URL pointing to a disposable PostGIS database"]
    fn live_postgis_coordinates_bit_exact() {
        use topobuf::{
            wkb::{self, Dialect, Endian, WkbGeometry},
            Geometry,
        };
        let url = std::env::var("TOPOBUF_TEST_DATABASE_URL").expect("test DSN is required");
        let g = WkbGeometry {
            dimensions: 3,
            srid: Some(3857),
            geometry: Geometry::LineString(vec![
                [120.12345678901234, -0., f64::from_bits(1)],
                [120.12345678901234, -0., f64::from_bits(1)],
                [120.12345678901234f64.next_up(), 0., -0.],
                [20_037_508.342789244, -45.98765432109876, 0.1],
            ]),
        };
        let binary = wkb::encode(&g, Dialect::Ewkb, Endian::Little).unwrap();
        let hex: String = binary.iter().map(|b| format!("{b:02x}")).collect();
        let query = format!("SELECT ST_AsEWKB(ST_GeomFromEWKB(decode('{hex}','hex'))) AS wkb");
        let mut client = postgres::Client::connect(&url, postgres::NoTls).unwrap();
        let source: Vec<u8> = client.query_one(&query, &[]).unwrap().get(0);
        let expected = wkb::decode(&source, &topobuf::Limits::default()).unwrap();
        let settings = ExportOptions::query(query);
        let bytes = export_from_client(
            &mut client,
            &settings,
            Vec::new(),
            &EncodeOptions::default(),
        )
        .unwrap();
        let ds = topobuf::decode(&bytes, &topobuf::Limits::default()).unwrap();
        let restored = WkbGeometry {
            geometry: ds.layers[0].features[0].geometry.clone().unwrap(),
            dimensions: ds.dimensions,
            srid: ds.srid,
        };
        assert_eq!(
            expected
                .geometry
                .try_map(&mut |p| Ok(p.map(f64::to_bits)))
                .unwrap(),
            restored
                .geometry
                .try_map(&mut |p| Ok(p.map(f64::to_bits)))
                .unwrap()
        );
        assert_eq!(
            source,
            wkb::encode(&restored, Dialect::Ewkb, Endian::Little).unwrap()
        );
    }
}
