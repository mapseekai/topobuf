mod stream;
use anyhow::{bail, ensure, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};
use topobuf::{
    self,
    spool::{read_line_limited, Spool},
    wkb::{self, Dialect, Endian},
    Compression, Dataset, EncodeOptions, Feature, FeatureId, Layer, Limits, Reader,
};

#[derive(Parser)]
#[command(
    name = "topobuf",
    version,
    about = "Shared-topology binary GIS transport and WKB/EWKB conversion"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Encode GeoJSON, TopoJSON, binary/hex WKB/EWKB, or streaming NDJSON.
    Encode(Encode),
    /// Decode to GeoJSON/TopoJSON or WKB/EWKB; no implicit reprojection.
    Decode(Decode),
    /// Read file metadata and index. --verify also validates every chunk.
    Inspect {
        input: PathBuf,
        #[arg(long)]
        verify: bool,
    },
    /// Validate every chunk without collecting the complete dataset.
    Validate { input: PathBuf },
    /// Export an explicitly selected PostGIS table/view or read-only SQL query.
    Postgis(Postgis),
}
#[derive(Args, Clone)]
struct Encoding {
    /// Chunk layout: spatial (joint Morton), layer (per-layer Morton), sequential (input order per layer).
    #[arg(long, default_value = "spatial")]
    partition: topobuf::Partition,
    /// Alias for --partition layer.
    #[arg(long, conflicts_with = "partition")]
    spatial_sort: bool,
    #[arg(long, default_value = "zstd")]
    compression: Compression,
    #[arg(long, default_value_t = 10_000)]
    chunk_features: usize,
    #[arg(long, default_value_t = 250_000)]
    chunk_coordinates: usize,
    #[arg(long, default_value_t = 536_870_912)]
    max_decoded_bytes: usize,
}
impl Encoding {
    fn options(&self) -> EncodeOptions {
        EncodeOptions {
            partition: if self.spatial_sort {
                topobuf::Partition::Layer
            } else {
                self.partition
            },
            compression: self.compression,
            chunk_features: self.chunk_features,
            chunk_coordinates: self.chunk_coordinates,
            limits: Limits {
                max_decoded_bytes: self.max_decoded_bytes,
                ..Default::default()
            },
        }
    }
}
#[derive(Args)]
struct Encode {
    input: PathBuf,
    output: PathBuf,
    #[arg(long, default_value = "auto")]
    from: String,
    #[arg(long, default_value = "default")]
    layer: String,
    #[arg(long)]
    srid: Option<u32>,
    /// Explicit EPSG authority, distinct from the database-local EWKB SRID.
    #[arg(long)]
    epsg: Option<u32>,
    #[arg(long,value_parser=clap::value_parser!(u32).range(2..=3))]
    dimensions: Option<u32>,
    /// Type hint for NULL WKB records: point, multipoint, linestring, multilinestring, polygon, multipolygon.
    #[arg(long,value_parser=parse_kind)]
    geometry_type: Option<i32>,
    #[arg(long)]
    force: bool,
    #[command(flatten)]
    encoding: Encoding,
}
#[derive(Args)]
struct Decode {
    input: PathBuf,
    output: PathBuf,
    #[arg(long, default_value = "geojson")]
    to: String,
    #[arg(long)]
    layer: Option<String>,
    #[arg(long)]
    feature_index: Option<usize>,
    #[arg(long, value_delimiter = ',', num_args = 1, allow_hyphen_values = true)]
    bbox: Option<Vec<f64>>,
    /// Emit native CRS GeoJSON-shaped data instead of claiming RFC 7946 output.
    #[arg(long)]
    allow_native_json: bool,
    #[arg(long)]
    big_endian: bool,
    #[arg(long)]
    force: bool,
    #[arg(long, default_value_t = 536_870_912)]
    max_decoded_bytes: usize,
    #[arg(long, default_value_t = 1_000_000)]
    max_features: usize,
}
#[derive(Args)]
struct Postgis {
    output: PathBuf,
    #[arg(long, env = "TOPOBUF_DATABASE_URL", hide_env_values = true)]
    database_url: String,
    #[arg(
        long,
        conflicts_with = "sql_file",
        required_unless_present = "sql_file"
    )]
    table: Option<String>,
    #[arg(long, conflicts_with = "table")]
    sql_file: Option<PathBuf>,
    #[arg(long, default_value = "public")]
    schema: String,
    #[arg(long, default_value = "geom")]
    geometry: String,
    #[arg(long)]
    id: Option<String>,
    #[arg(long, default_value = "default")]
    layer: String,
    #[arg(long)]
    srid: Option<u32>,
    #[arg(long,value_parser=clap::value_parser!(u32).range(2..=3))]
    dimensions: Option<u32>,
    #[arg(long,value_parser=parse_kind)]
    geometry_type: Option<i32>,
    #[arg(long, default_value_t = 1000)]
    batch_size: usize,
    /// Disable TLS explicitly. Intended for loopback/disposable integration databases.
    #[arg(long)]
    allow_plaintext: bool,
    #[arg(long, default_value_t = 300_000)]
    statement_timeout_ms: u64,
    #[arg(long, default_value_t = 17_179_869_184)]
    max_spool_bytes: u64,
    #[arg(long)]
    force: bool,
    #[command(flatten)]
    encoding: Encoding,
}
fn parse_kind(s: &str) -> Result<i32, String> {
    match s.to_ascii_lowercase().as_str() {
        "point" => Ok(1),
        "multipoint" => Ok(2),
        "linestring" => Ok(3),
        "multilinestring" => Ok(4),
        "polygon" => Ok(5),
        "multipolygon" => Ok(6),
        _ => Err("unknown geometry type".into()),
    }
}
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    ensure!(
        file.metadata()?.len() <= limit as u64,
        "input file exceeds in-memory limit; use NDJSON streaming"
    );
    let mut out = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut out)?;
    ensure!(out.len() <= limit, "input grew beyond byte limit");
    Ok(out)
}
fn atomic_output(
    path: &Path,
    force: bool,
    write: impl FnOnce(&mut File) -> Result<()>,
) -> Result<()> {
    ensure!(
        force || !path.exists(),
        "output exists; use --force to replace it atomically"
    );
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    write(temp.as_file_mut())?;
    temp.as_file_mut().sync_all()?;
    if force {
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    eprintln!("Written {}", path.display());
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("topobuf: {error:#}");
        std::process::exit(1);
    }
}
fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Encode(args) => encode_command(args),
        Command::Decode(args) => decode_command(args),
        Command::Inspect { input, verify } => {
            let mut reader = Reader::open(File::open(input)?, Limits::default())?;
            let report = if verify {
                Some(reader.validate()?)
            } else {
                None
            };
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({"wire_version":"0.2","coordinate_storage":"FLOAT64_BITS (lossless)","file_bytes":reader.file_len(),"metadata":reader.metadata(),"index":reader.index(),"validation":report})
                )?
            );
            Ok(())
        }
        Command::Validate { input } => {
            let mut reader = Reader::open(File::open(input)?, Limits::default())?;
            println!("{}", serde_json::to_string_pretty(&reader.validate()?)?);
            Ok(())
        }
        Command::Postgis(args) => {
            let options = args.encoding.options();
            let source = if let Some(path) = &args.sql_file {
                topobuf_postgis::Source::Query(String::from_utf8(read_bounded(path, 1024 * 1024)?)?)
            } else {
                topobuf_postgis::Source::Table {
                    schema: args.schema,
                    table: args.table.context("table is required")?,
                    geometry: args.geometry,
                    id: args.id,
                }
            };
            let settings = topobuf_postgis::ExportOptions {
                source,
                layer: args.layer,
                srid: args.srid,
                dimensions: args.dimensions,
                null_geometry_type: args.geometry_type,
                batch_size: args.batch_size,
                allow_plaintext: args.allow_plaintext,
                statement_timeout_ms: args.statement_timeout_ms,
                max_spool_bytes: args.max_spool_bytes,
            };
            atomic_output(&args.output, args.force, |file| {
                topobuf_postgis::export(
                    &args.database_url,
                    &settings,
                    BufWriter::new(file),
                    &options,
                )?
                .flush()?;
                Ok(())
            })
        }
    }
}
fn encode_command(args: Encode) -> Result<()> {
    let options = args.encoding.options();
    let format = if args.from == "auto" {
        match args
            .input
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "topojson" => "topojson",
            "wkb" => "wkb",
            "ewkb" => "ewkb",
            "hex" | "hexwkb" | "hexewkb" => "wkb-hex",
            "ndjson" | "jsonl" => "wkb-ndjson",
            _ => "json",
        }
        .to_owned()
    } else {
        args.from.clone()
    };
    if format == "wkb-ndjson" || format == "ewkb-ndjson" || format == "geojson-ndjson" {
        return atomic_output(&args.output, args.force, |file| {
            encode_stream(&args, &format, BufWriter::new(file), &options)
        });
    }
    let bytes = read_bounded(&args.input, options.limits.max_input_bytes)?;
    let mut dataset = match format.as_str() {
        "json" => {
            let v: Value = serde_json::from_slice(&bytes)?;
            if v.get("type").and_then(Value::as_str) == Some("Topology") {
                topobuf::topojson::from_slice(&bytes, args.epsg.or(args.srid), &options.limits)?
            } else {
                topobuf::geojson::from_value(
                    &v,
                    &args.layer,
                    args.epsg.or(args.srid),
                    &options.limits,
                )?
            }
        }
        "geojson" => topobuf::geojson::from_slice(
            &bytes,
            &args.layer,
            args.epsg.or(args.srid),
            &options.limits,
        )?,
        "topojson" => {
            topobuf::topojson::from_slice(&bytes, args.epsg.or(args.srid), &options.limits)?
        }
        "wkb" | "ewkb" | "wkb-hex" | "ewkb-hex" => {
            let parsed = if format.ends_with("-hex") {
                wkb::decode_hex(std::str::from_utf8(&bytes)?, &options.limits)?
            } else {
                wkb::decode(&bytes, &options.limits)?
            };
            if let (Some(a), Some(b)) = (args.srid, parsed.srid) {
                ensure!(
                    a == b,
                    "SRID hint conflicts with EWKB; no reprojection was performed"
                );
            }
            Dataset {
                dimensions: parsed.dimensions,
                srid: args.epsg,
                source_srid: args.srid.or(parsed.srid),
                layers: vec![Layer {
                    name: args.layer.clone(),
                    geometry_type: parsed.geometry.kind(),
                    features: vec![Feature::new(parsed.geometry)],
                }],
                ..Default::default()
            }
        }
        _ => bail!("unsupported --from format {format}"),
    };
    if let Some(d) = args.dimensions {
        ensure!(
            d == dataset.dimensions,
            "dimension hint conflicts with source geometry"
        );
    }
    if dataset.name.is_empty() {
        dataset.name = args
            .input
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
    }
    atomic_output(&args.output, args.force, |file| {
        topobuf::write_dataset(BufWriter::new(file), &dataset, &options)?.flush()?;
        Ok(())
    })
}
fn encode_stream<W: Write>(
    args: &Encode,
    format: &str,
    output: W,
    options: &EncodeOptions,
) -> Result<()> {
    let mut storage = tempfile::tempfile()?;
    let mut spool = Spool::new(
        &mut storage,
        args.layer.clone(),
        args.dimensions,
        args.srid,
        options.limits.clone(),
    )?;
    if let Some(epsg) = args.epsg {
        spool.set_reference(topobuf::SpatialReference {
            epsg: Some(epsg),
            ..Default::default()
        })?;
    }
    let mut context_seen = false;
    let mut reader = BufReader::new(File::open(&args.input)?);
    let mut line = Vec::new();
    let mut number = 0usize;
    while read_line_limited(&mut reader, options.limits.max_proto_bytes, &mut line)? {
        number += 1;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let record: Value = serde_json::from_slice(&line)?;
        if record.get("type").and_then(Value::as_str) == Some("TopoBufContext") {
            ensure!(
                !context_seen && spool.rows() == 0,
                "context header must appear once before feature records"
            );
            ensure!(
                record.get("version").and_then(Value::as_u64) == Some(1),
                "unsupported NDJSON context version"
            );
            let ds: Dataset = serde_json::from_value(
                record
                    .get("dataset")
                    .context("missing context dataset")?
                    .clone(),
            )?;
            ensure!(
                ds.layers.iter().all(|l| l.features.is_empty()),
                "context must not contain feature data"
            );
            ds.validate(&options.limits)?;
            spool.observe_context(&ds, Some(ds.dimensions))?;
            context_seen = true;
            continue;
        }
        let row = || -> Result<()> {
            if format == "geojson-ndjson" {
                let mut value = record;
                if context_seen
                    && value.get("topobuf:reference").is_none()
                    && value.get("topobuf:srid").is_none()
                    && value.get("topobuf:wkt").is_none()
                {
                    value["topobuf:reference"] = serde_json::to_value(spool.reference())?;
                }
                if context_seen && value.get("topobuf:dimensions").is_none() {
                    value["topobuf:dimensions"] = json!(spool.dimensions());
                }
                let explicit_layer =
                    value.get("topobuf:layer").is_some() || value.get("topobuf:layers").is_some();
                let mut ds = topobuf::geojson::from_value(
                    &value,
                    &args.layer,
                    args.epsg.or(args.srid),
                    &options.limits,
                )?;
                if !explicit_layer {
                    for layer in &mut ds.layers {
                        let old = layer.name.clone();
                        layer.name = format!(
                            "{}/{}",
                            old,
                            topobuf::model::kind_name(layer.geometry_type)?
                        );
                        if let Some(s) = ds.schemas.remove(&old) {
                            ds.schemas.insert(layer.name.clone(), s);
                        }
                    }
                }
                let known_dimensions = if value.get("topobuf:dimensions").is_some()
                    || ds.layers.iter().flat_map(|l| &l.features).any(|f| {
                        f.geometry
                            .as_ref()
                            .is_some_and(|g| g.coordinate_count() > 0)
                    }) {
                    Some(ds.dimensions)
                } else {
                    args.dimensions
                };
                if value.get("topobuf:schemas").is_none() {
                    ds.schemas.clear();
                }
                spool.observe_context(&ds, known_dimensions)?;
                let source_srid = ds.source_srid;
                for layer in ds.layers {
                    for feature in layer.features {
                        spool.push_feature(
                            &layer.name,
                            layer.geometry_type,
                            feature,
                            known_dimensions,
                            source_srid,
                        )?;
                    }
                }
            } else {
                let v = record;
                let base = v
                    .get("layer")
                    .and_then(Value::as_str)
                    .unwrap_or(&args.layer);
                let hex = v
                    .get("wkb")
                    .or_else(|| v.get("ewkb"))
                    .context("record requires a wkb or ewkb field")?;
                let parsed = if hex.is_null() {
                    None
                } else {
                    Some(wkb::decode_hex(
                        hex.as_str().context("WKB must be a hexadecimal string")?,
                        &options.limits,
                    )?)
                };
                let hint = v
                    .get("geometry_type")
                    .and_then(Value::as_i64)
                    .map(i32::try_from)
                    .transpose()?
                    .or(args.geometry_type);
                let kind = parsed
                    .as_ref()
                    .map(|g| g.geometry.kind())
                    .or(hint)
                    .context("NULL WKB requires geometry_type")?;
                let id = FeatureId::from_json(v.get("id").unwrap_or(&Value::Null))?;
                let properties = match v.get("properties") {
                    None | Some(Value::Null) => BTreeMap::new(),
                    Some(Value::Object(p)) => {
                        p.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
                    }
                    _ => bail!("properties must be an object"),
                };
                let record_srid = v
                    .get("srid")
                    .filter(|v| !v.is_null())
                    .map(|v| {
                        Ok::<u32, anyhow::Error>(
                            v.as_u64().context("invalid record SRID")?.try_into()?,
                        )
                    })
                    .transpose()?;
                let d = parsed.as_ref().map(|g| g.dimensions).or(args.dimensions);
                let srid = parsed.as_ref().and_then(|g| g.srid);
                if let (Some(a), Some(b)) = (record_srid, srid) {
                    ensure!(a == b, "record SRID conflicts with EWKB");
                }
                let feature = Feature {
                    id,
                    properties,
                    geometry: parsed.map(|g| g.geometry),
                };
                let name = if v.get("layer").is_some() {
                    base.to_owned()
                } else {
                    format!("{base}/{}", topobuf::model::kind_name(kind)?)
                };
                spool.push_feature(&name, kind, feature, d, srid.or(record_srid))?;
            }
            Ok(())
        };
        row().with_context(|| format!("input line {number}"))?;
    }
    spool.write_to(output, options)?.flush()?;
    Ok(())
}
fn decode_command(args: Decode) -> Result<()> {
    let limits = Limits {
        max_decoded_bytes: args.max_decoded_bytes,
        max_features: args.max_features,
        ..Default::default()
    };
    let mut reader = Reader::open(File::open(&args.input)?, limits.clone())?;
    match args.to.as_str() {
        "geojson" | "wkb-ndjson" | "ewkb-ndjson" => return stream::decode(&args, &mut reader),
        "wkb" | "ewkb" | "wkb-hex" | "ewkb-hex" => return stream::single(&args, &mut reader),
        "topojson" => {}
        other => bail!("unsupported --to format {other}"),
    }
    ensure!(
        args.feature_index.is_none(),
        "--feature-index requires single WKB/EWKB output"
    );
    let mut ds = if let Some(b) = &args.bbox {
        let indexes =
            reader.query_bbox(b.as_slice().try_into().context("bbox needs four values")?)?;
        reader.read_selected(&indexes)?
    } else {
        reader.read_all()?
    };
    if let Some(name) = &args.layer {
        ensure!(ds.layers.iter().any(|l| &l.name == name), "layer not found");
        ds.layers.retain(|l| &l.name == name);
        ds.schemas.retain(|key, _| key == name);
    }
    atomic_output(&args.output, args.force, |file| {
        let mut out = BufWriter::new(file);
        serde_json::to_writer(
            &mut out,
            &topobuf::topojson::to_value(
                &ds,
                &EncodeOptions {
                    limits,
                    ..Default::default()
                },
            )?,
        )?;
        out.flush()?;
        Ok(())
    })
}
