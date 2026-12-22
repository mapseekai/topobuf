//! Incremental output adapters: never collect the whole dataset.
use crate::{Decode, atomic_output};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    fs::File,
    io::{BufWriter, Write},
};
use topobuf::{
    Dimensions, Reader,
    geojson::CrsOutput,
    wkb::{self, Dialect, Endian},
};

pub(super) fn decode(args: &Decode, reader: &mut Reader<File>) -> Result<()> {
    ensure!(
        args.feature_index.is_none(),
        "--feature-index is only for single WKB/EWKB output"
    );
    let indexes = if let Some(b) = &args.bbox {
        reader.query_bbox(b.as_slice().try_into().context("bbox needs four values")?)?
    } else {
        (0..reader.index().entries.len()).collect()
    };
    let mut context = reader.dataset_skeleton()?;
    if let Some(name) = &args.layer {
        ensure!(
            context.layers.iter().any(|l| &l.name == name),
            "layer not found"
        );
        context.layers.retain(|l| &l.name == name);
        context.schemas.retain(|key, _| key == name);
    }
    let ids: Vec<u32> = reader
        .metadata()
        .layers
        .iter()
        .filter(|s| args.layer.as_ref().is_none_or(|name| name == &s.name))
        .map(|s| s.id)
        .collect();
    let reference = context.reference();
    let dimensions = context.dimensions;
    let endian = if args.big_endian {
        Endian::Big
    } else {
        Endian::Little
    };
    atomic_output(&args.output, args.force, |file| {
        let mut out = BufWriter::new(file);
        if args.to == "geojson" {
            let crs_output = if args.allow_native_json {
                CrsOutput::Native
            } else {
                CrsOutput::Rfc7946
            };
            let root = topobuf::geojson::to_value(&context, crs_output)?;
            out.write_all(b"{")?;
            for (key, value) in root.as_object().context("GeoJSON context object")? {
                if key == "features" {
                    continue;
                }
                serde_json::to_writer(&mut out, key)?;
                out.write_all(b":")?;
                serde_json::to_writer(&mut out, value)?;
                out.write_all(b",")?;
            }
            out.write_all(b"\"features\":[")?;
            let mut first = true;
            reader.for_each_feature(&indexes,&ids, |schema, feature| {
                if !first {out.write_all(b",")?;} first=false;
                let mut value=json!({"type":"Feature","geometry":feature.geometry.as_ref().map(|g| topobuf::geojson::geometry_value(g,dimensions)),"properties":feature.properties,"topobuf:layer":schema.name});
                if feature.geometry.is_none() {value["topobuf:geometryType"]=json!(schema.geometry_type);}
                if let Some(id)=feature.id {value["id"]=serde_json::to_value(id)?;}
                serde_json::to_writer(&mut out,&value)?;
                Ok(())
            })?;
            out.write_all(b"]}")?;
        } else {
            let dialect = if args.to.starts_with("ewkb") {
                Dialect::Ewkb
            } else {
                Dialect::Wkb
            };
            serde_json::to_writer(
                &mut out,
                &json!({"type":"TopoBufContext","version":1,"dataset":context}),
            )?;
            out.write_all(b"\n")?;
            reader.for_each_feature(&indexes,&ids, |schema,feature| {
                let bytes=feature.geometry.as_ref().map(|g| wkb::encode_ref(g,dimensions,reference.ewkb_srid(),dialect,endian)).transpose()?;
                let mut value=json!({"layer":schema.name,"geometry_type":schema.geometry_type,"srid":reference.ewkb_srid(),"wkb":bytes.map(hex::encode),"properties":feature.properties});
                if let Some(id)=feature.id {value["id"]=serde_json::to_value(id)?;}
                serde_json::to_writer(&mut out,&value)?;out.write_all(b"\n")?;
                Ok(())
            })?;
        }
        out.flush()?;
        Ok(())
    })
}

pub(super) fn single(args: &Decode, reader: &mut Reader<File>) -> Result<()> {
    let schemas: Vec<_> = reader
        .metadata()
        .layers
        .iter()
        .filter(|s| args.layer.as_ref().is_none_or(|name| name == &s.name))
        .cloned()
        .collect();
    ensure!(
        !schemas.is_empty(),
        "layer not found or dataset has no layers"
    );
    let mut ordinal = args.feature_index.unwrap_or(0) as u64;
    let feature = if let Some(b) = &args.bbox {
        let indexes =
            reader.query_bbox(b.as_slice().try_into().context("bbox needs four values")?)?;
        let mut chosen = None;
        let mut count = 0u64;
        for schema in &schemas {
            reader.for_each_feature(&indexes, &[schema.id], |_, feature| {
                if count == ordinal {
                    chosen = Some(feature);
                }
                count = count
                    .checked_add(1)
                    .ok_or_else(|| std::io::Error::other("feature count overflow"))?;
                Ok(())
            })?;
        }
        ensure!(
            args.feature_index.is_some() || count == 1,
            "single output requires one selected feature or --feature-index"
        );
        chosen.context("feature index out of range")?
    } else {
        let count = schemas.iter().try_fold(0u64, |n, s| {
            n.checked_add(s.feature_count)
                .context("feature count overflow")
        })?;
        ensure!(
            args.feature_index.is_some() || count == 1,
            "single output requires one feature or --feature-index"
        );
        ensure!(ordinal < count, "feature index out of range");
        let mut target = None;
        for schema in &schemas {
            if ordinal < schema.feature_count {
                target = Some((schema.id, ordinal));
                break;
            }
            ordinal -= schema.feature_count;
        }
        let (layer, row) = target.context("feature index out of range")?;
        reader.feature_at(layer, row)?
    };
    let geometry = feature
        .geometry
        .as_ref()
        .context("NULL has no WKB representation; use NDJSON")?;
    let dialect = if args.to.starts_with("ewkb") {
        Dialect::Ewkb
    } else {
        Dialect::Wkb
    };
    let endian = if args.big_endian {
        Endian::Big
    } else {
        Endian::Little
    };
    let reference = topobuf::SpatialReference::from_proto(reader.metadata().crs.as_ref())?;
    let bytes = wkb::encode_ref(
        geometry,
        Dimensions::try_from(reader.metadata().dimensions)?,
        reference.ewkb_srid(),
        dialect,
        endian,
    )?;
    atomic_output(&args.output, args.force, |file| {
        if args.to.ends_with("-hex") {
            writeln!(file, "{}", hex::encode(&bytes))?;
        } else {
            file.write_all(&bytes)?;
        }
        Ok(())
    })
}
