//! Read-only, snapshot-consistent PostGIS export through an EWKB cursor.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod catalog;
mod error;

#[doc(inline)]
pub use error::{Error, Result};
use error::{ResultExt, bail, ensure};
use postgres::{Client, Config, IsolationLevel, config::SslMode, types::Type};
use serde_json::Value;
use std::{collections::BTreeMap, io::Write};
use topobuf::{
    Dataset, Dimensions, EncodeOptions, FeatureId, GeometryKind, Layer,
    spool::{Spool, SpoolOptions},
};

/// Input source for a PostGIS export job.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum Source {
    /// Export a table or view inspected via PostgreSQL catalogs and `postgis_typmod_*`.
    Table {
        /// Schema containing the table or view.
        schema: String,
        /// Table or view name.
        table: String,
        /// Geometry column name.
        geometry: String,
        /// Optional feature ID column name.
        id: Option<String>,
    },
    /// Custom SQL query returning `wkb bytea` and optional `id` / `properties` JSON columns.
    Query(String),
}

/// Configuration controlling a PostGIS export transaction and spool.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    /// Table or query source to export.
    pub source: Source,
    /// Base layer name used for exported features.
    pub layer: String,
    /// Explicit source SRID override when metadata lacks one.
    pub srid: Option<u32>,
    /// Explicit coordinate dimensionality override.
    pub dimensions: Option<Dimensions>,
    /// Explicit geometry kind used when all or some rows contain `NULL` geometries.
    pub null_geometry_type: Option<GeometryKind>,
    /// Number of rows fetched per PostgreSQL cursor batch (`1..=100_000`).
    pub batch_size: usize,
    /// Disable TLS requirement when `true` (use only for trusted local connections).
    pub allow_plaintext: bool,
    /// `statement_timeout` applied to the read-only export transaction in milliseconds.
    pub statement_timeout_ms: u64,
    /// Maximum disk usage permitted for the temporary staging spool.
    pub max_spool_bytes: u64,
}

impl ExportOptions {
    /// Builds default export options for a custom SQL query.
    #[must_use]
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

    /// Builds default export options for a PostGIS table or view.
    #[must_use]
    pub fn table(schema: String, table: String, geometry: String, id: Option<String>) -> Self {
        let mut options = Self::query(String::new());
        options.source = Source::Table {
            schema,
            table,
            geometry,
            id,
        };
        options
    }

    /// Sets the target base layer name.
    #[must_use]
    pub fn with_layer(mut self, layer: String) -> Self {
        self.layer = layer;
        self
    }

    /// Sets the optional source SRID override.
    #[must_use]
    pub const fn with_srid(mut self, srid: Option<u32>) -> Self {
        self.srid = srid;
        self
    }

    /// Sets the optional coordinate dimensionality override.
    #[must_use]
    pub const fn with_dimensions(mut self, dimensions: Option<Dimensions>) -> Self {
        self.dimensions = dimensions;
        self
    }

    /// Sets the optional geometry kind used for `NULL` geometries.
    #[must_use]
    pub const fn with_null_geometry_type(mut self, kind: Option<GeometryKind>) -> Self {
        self.null_geometry_type = kind;
        self
    }

    /// Sets the cursor fetch batch size.
    #[must_use]
    pub const fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = batch_size;
        self
    }

    /// Enables or disables plaintext PostgreSQL connections.
    #[must_use]
    pub const fn with_allow_plaintext(mut self, allow_plaintext: bool) -> Self {
        self.allow_plaintext = allow_plaintext;
        self
    }

    /// Sets the per-transaction `statement_timeout` in milliseconds.
    #[must_use]
    pub const fn with_statement_timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.statement_timeout_ms = timeout_ms;
        self
    }

    /// Sets the maximum temporary spool size in bytes.
    #[must_use]
    pub const fn with_max_spool_bytes(mut self, max_spool_bytes: u64) -> Self {
        self.max_spool_bytes = max_spool_bytes;
        self
    }
}

fn identifier(s: &str) -> Result<String> {
    ensure!(
        !s.is_empty() && !s.contains('\0'),
        "empty/NUL SQL identifier"
    );
    Ok(format!("\"{}\"", s.replace('"', "\"\"")))
}

/// Connects to PostgreSQL using `database_url` and exports rows into `output`.
///
/// # Errors
///
/// Returns an error if DSN parsing, TLS setup, connection, query validation, or encoding fails.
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

/// Exports rows using an existing client inside a `READ ONLY`, `REPEATABLE READ` transaction.
///
/// The supplied client determines TLS policy.
///
/// # Errors
///
/// Returns an error if options, table metadata, query columns, row values, or encoding fail.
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
    let temporary = tempfile::tempfile()?;
    let mut spool = Spool::new(
        temporary,
        SpoolOptions {
            name: settings.layer.clone(),
            dimensions: settings.dimensions,
            srid: settings.srid,
            limits: encoding.limits.clone(),
            max_bytes: settings.max_spool_bytes,
        },
    )?;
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
            let info = catalog::describe(&mut tx, schema, table, geometry, id.as_deref())?;
            if let (Some(a), Some(b)) = (null_kind, info.kind) {
                ensure!(a == b, "geometry-type hint conflicts with table definition");
            }
            null_kind = null_kind.or(info.kind);
            if let Some(srid) = info.source_srid {
                spool.set_reference(catalog::reference(&mut tx, srid)?)?;
            }
            if let Some(kind) = null_kind {
                let name = format!("{}/{}", settings.layer, kind.as_str());
                let mut context = Dataset {
                    dimensions: info
                        .dimensions
                        .or(settings.dimensions)
                        .unwrap_or(Dimensions::Xy),
                    ..Default::default()
                };
                context.set_reference(spool.reference().clone())?;
                context.layers.push(Layer {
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
                if let Some(srid) = parsed.srid
                    && spool.reference().source_srid().is_none()
                {
                    spool.set_reference(catalog::reference(&mut tx, srid)?)?;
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
    Ok(spool.write_to(output, encoding)?)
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
        let settings = ExportOptions::query("SELECT ST_AsEWKB(g) AS wkb, to_jsonb(id) AS id, jsonb_build_object('name','parcel-'||id,'nullable',NULL,'n',id*10) AS properties FROM (VALUES (1,ST_GeomFromText('POLYGON((0 0,1 0,1 1,0 1,0 0))',4326)), (2,ST_GeomFromText('POLYGON((1 0,2 0,2 1,1 1,1 0))',4326)), (3,NULL::geometry)) AS v(id,g) ORDER BY id".to_string())
            .with_allow_plaintext(true)
            .with_batch_size(1)
            .with_null_geometry_type(Some(GeometryKind::Polygon));
        let options = EncodeOptions::default();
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
            Geometry,
            wkb::{self, Dialect, Endian, WkbGeometry},
        };
        let url = std::env::var("TOPOBUF_TEST_DATABASE_URL").expect("test DSN is required");
        let g = WkbGeometry {
            dimensions: Dimensions::Xyz,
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
