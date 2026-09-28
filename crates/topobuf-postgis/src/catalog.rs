//! Database type and CRS provenance resolution; no coordinate transformations.
use crate::identifier;
use anyhow::{ensure, Context, Result};
use postgres::Transaction;
use topobuf::{proto, Authority, LayerDefinition, SpatialReference};

pub(crate) struct Table {
    pub sql: String,
    pub kind: Option<i32>,
    pub dimensions: Option<u32>,
    pub source_srid: Option<u32>,
    pub definition: Option<LayerDefinition>,
}

pub(crate) fn reference(tx: &mut Transaction<'_>, source_srid: u32) -> Result<SpatialReference> {
    let mut r = SpatialReference {
        source_srid: Some(source_srid),
        ..Default::default()
    };
    let rows = tx.query(
        "SELECT auth_name, auth_srid, srtext FROM spatial_ref_sys WHERE srid=$1",
        &[&i32::try_from(source_srid)?],
    )?;
    if let Some(row) = rows.first() {
        let authority: Option<String> = row.try_get(0)?;
        let code: Option<i32> = row.try_get(1)?;
        let wkt: Option<String> = row.try_get(2)?;
        if let (Some(name), Some(code)) = (authority.filter(|s| !s.is_empty()), code) {
            if name.eq_ignore_ascii_case("EPSG") && code > 0 {
                r.epsg = Some(code as u32);
            }
            r.authority = Some(Authority {
                name,
                code: code.to_string(),
            });
        }
        if r.epsg.is_none() {
            r.wkt = wkt.unwrap_or_default();
        }
    }
    r.validate()?;
    Ok(r)
}

pub(crate) fn describe(
    tx: &mut Transaction<'_>,
    schema: &str,
    table: &str,
    geometry: &str,
    id: &Option<String>,
) -> Result<Table> {
    let rows = tx.query(
        r#"
WITH RECURSIVE resolved AS (
 SELECT a.attnum, a.attname, a.atttypid AS oid, a.atttypmod AS modifier, 0 AS depth
 FROM pg_catalog.pg_attribute a
 JOIN pg_catalog.pg_class c ON c.oid=a.attrelid
 JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
 WHERE n.nspname=$1 AND c.relname=$2 AND a.attnum>0 AND NOT a.attisdropped
 UNION ALL
 SELECT r.attnum,r.attname,t.typbasetype,
        CASE WHEN r.modifier>=0 THEN r.modifier ELSE t.typtypmod END,r.depth+1
 FROM resolved r JOIN pg_catalog.pg_type t ON t.oid=r.oid
 WHERE t.typtype='d' AND r.depth<32
)
SELECT r.attname,t.typname,r.modifier,t.typtype::text
FROM resolved r JOIN pg_catalog.pg_type t ON t.oid=r.oid
WHERE t.typtype<>'d' OR r.depth=32 ORDER BY r.attnum
"#,
        &[&schema, &table],
    )?;
    ensure!(
        !rows.is_empty(),
        "source table/view has no accessible columns"
    );
    let cols: Vec<(String, String, i32, String)> = rows
        .iter()
        .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
        .collect();
    ensure!(
        cols.iter().all(|c| c.3 != "d"),
        "domain nesting exceeds supported depth"
    );
    let geom = cols
        .iter()
        .find(|c| c.0 == geometry)
        .context("geometry column not found")?;
    ensure!(
        geom.1 == "geometry",
        "selected column must be PostGIS geometry"
    );
    let mut result = Table {
        sql: String::new(),
        kind: None,
        dimensions: None,
        source_srid: None,
        definition: None,
    };
    if geom.2 >= 0 {
        let row = tx.query_one(
            "SELECT postgis_typmod_type($1),postgis_typmod_dims($1),postgis_typmod_srid($1)",
            &[&geom.2],
        )?;
        let kind: String = row.get(0);
        let dimensions: i32 = row.get(1);
        let srid: i32 = row.get(2);
        ensure!(
            !kind.to_uppercase().ends_with('M'),
            "M/ZM geometry columns are not supported"
        );
        result.kind = match kind.trim_end_matches('Z').to_lowercase().as_str() {
            "point" => Some(1),
            "multipoint" => Some(2),
            "linestring" => Some(3),
            "multilinestring" => Some(4),
            "polygon" => Some(5),
            "multipolygon" => Some(6),
            _ => None,
        };
        result.dimensions = Some(u32::try_from(dimensions)?);
        result.source_srid = (srid > 0).then_some(srid as u32);
    }
    let mut attributes = Vec::new();
    let mut properties = Vec::new();
    let mut typed = true;
    for (name, ty, _, type_class) in &cols {
        if name == geometry || id.as_ref() == Some(name) {
            continue;
        }
        ensure!(
            ty != "geometry" && ty != "geography",
            "additional geometry columns require explicit SQL"
        );
        let wire = match ty.as_str() {
            "bool" => Some(1),
            "int2" | "int4" | "int8" => Some(4),
            "float4" => Some(6),
            "float8" => Some(7),
            "numeric" | "money" | "text" | "varchar" | "bpchar" | "name" | "uuid" | "date"
            | "time" | "timetz" | "timestamp" | "timestamptz" | "interval" => Some(8),
            _ if type_class == "e" => Some(8),
            _ => None,
        };
        ensure!(
            wire.is_some(),
            "unsupported table column type {}; use explicit SQL conversion",
            ty
        );
        typed &= wire.is_some();
        if let Some(kind) = wire {
            properties.push(proto::PropertySchema {
                name: name.clone(),
                r#type: kind,
            });
        }
        let quoted = identifier(name)?;
        let cast = if ty == "numeric" || ty == "money" {
            "::text"
        } else {
            ""
        };
        attributes.push(format!("t.{quoted}{cast} AS {quoted}"));
    }
    let (id_sql, id_type) = if let Some(name) = id {
        let ty = &cols
            .iter()
            .find(|c| &c.0 == name)
            .context("ID column not found")?
            .1;
        let id_type = match ty.as_str() {
            "int2" | "int4" | "int8" => Some(3),
            "uuid" | "text" | "varchar" | "bpchar" | "name" => Some(2),
            _ => None,
        };
        ensure!(
            id_type.is_some(),
            "unsupported table ID type {}; use explicit SQL conversion",
            ty
        );
        typed &= id_type.is_some();
        (
            format!("to_jsonb(t.{})", identifier(name)?),
            id_type.unwrap_or(0),
        )
    } else {
        ("NULL::jsonb".into(), 0)
    };
    let props = if attributes.is_empty() {
        "'{}'::jsonb".into()
    } else {
        format!(
            "(SELECT to_jsonb(p) FROM (SELECT {}) AS p)",
            attributes.join(", ")
        )
    };
    result.sql = format!(
        "SELECT ST_AsEWKB(t.{}) AS wkb,{id_sql} AS id,{props} AS properties FROM {}.{} AS t",
        identifier(geometry)?,
        identifier(schema)?,
        identifier(table)?
    );
    if typed {
        result.definition = Some(LayerDefinition {
            id_type,
            properties,
        });
    }
    Ok(result)
}
