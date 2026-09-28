//! Strict OGC/ISO WKB and PostGIS EWKB. XY/XYZ; endian is local to every child.
use crate::{model::*, Result};
use anyhow::{bail, ensure, Context};

#[derive(Debug, Clone, PartialEq)]
pub struct WkbGeometry {
    pub geometry: Geometry,
    pub dimensions: u32,
    pub srid: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Wkb,
    Ewkb,
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    points: usize,
    members: usize,
    limits: &'a Limits,
}
impl<'a> Parser<'a> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let end = self.pos.checked_add(N).context("WKB offset overflow")?;
        let s = self.bytes.get(self.pos..end).context("truncated WKB")?;
        self.pos = end;
        Ok(s.try_into().unwrap())
    }
    fn u32(&mut self, little: bool) -> Result<u32> {
        let b = self.take()?;
        Ok(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }
    fn f64(&mut self, little: bool) -> Result<f64> {
        let b = self.take()?;
        Ok(if little {
            f64::from_le_bytes(b)
        } else {
            f64::from_be_bytes(b)
        })
    }
    fn count(&mut self, little: bool, minimum_bytes: usize) -> Result<usize> {
        let n = self.u32(little)? as usize;
        ensure!(
            n <= self.limits.max_coordinates,
            "WKB element count limit exceeded"
        );
        ensure!(
            n <= (self.bytes.len() - self.pos) / minimum_bytes,
            "WKB count exceeds remaining input"
        );
        self.members = self.members.checked_add(n).context("WKB count overflow")?;
        ensure!(
            self.members <= self.limits.max_coordinates,
            "WKB aggregate element limit exceeded"
        );
        Ok(n)
    }
    fn coordinate(
        &mut self,
        little: bool,
        dimensions: u32,
        empty_point: bool,
    ) -> Result<Option<Coord>> {
        self.points += 1;
        ensure!(
            self.points <= self.limits.max_coordinates,
            "WKB coordinate limit exceeded"
        );
        let mut p = [0.0; 3];
        for value in &mut p[..dimensions as usize] {
            *value = self.f64(little)?;
        }
        if empty_point && p[..dimensions as usize].iter().all(|v| v.is_nan()) {
            return Ok(None);
        }
        ensure!(
            p[..dimensions as usize].iter().all(|v| v.is_finite()),
            "invalid non-finite WKB coordinate"
        );
        Ok(Some(p))
    }
    fn line(&mut self, little: bool, dimensions: u32) -> Result<Vec<Coord>> {
        let n = self.count(little, dimensions as usize * 8)?;
        let mut p = Vec::new();
        p.try_reserve_exact(n)?;
        for _ in 0..n {
            p.push(self.coordinate(little, dimensions, false)?.unwrap());
        }
        Ok(p)
    }
    fn geometry(
        &mut self,
        depth: usize,
        parent: Option<(u32, Option<u32>)>,
    ) -> Result<WkbGeometry> {
        ensure!(
            depth <= self.limits.max_depth,
            "WKB nesting depth limit exceeded"
        );
        let little = match self.take::<1>()?[0] {
            0 => false,
            1 => true,
            _ => bail!("invalid WKB byte order"),
        };
        let code = self.u32(little)?;
        ensure!(code & 0x1000_0000 == 0, "EWKB BBOX flag is not supported");
        let flags = code & 0xE000_0000;
        let raw = code & 0x0FFF_FFFF;
        let (kind, dimensions) = if flags != 0 {
            ensure!(raw < 1000, "mixed ISO and EWKB dimensional encodings");
            ensure!(
                code & 0x4000_0000 == 0,
                "M and ZM coordinates are not supported; no ordinates were dropped"
            );
            (raw, if code & 0x8000_0000 != 0 { 3 } else { 2 })
        } else {
            let dim_code = raw / 1000;
            ensure!(
                dim_code <= 1,
                "M/ZM or unknown ISO WKB dimensional encoding"
            );
            (raw % 1000, if dim_code == 1 { 3 } else { 2 })
        };
        let explicit_srid = if code & 0x2000_0000 != 0 {
            Some(self.u32(little)?)
        } else {
            None
        };
        let inherited_srid = parent.and_then(|p| p.1);
        if let Some((d, parent_srid)) = parent {
            ensure!(d == dimensions, "mixed dimensions in a WKB multi-geometry");
            if let (Some(a), Some(b)) = (explicit_srid, parent_srid) {
                ensure!(a == b, "conflicting child SRID");
            }
        }
        let mut srid = explicit_srid.or(inherited_srid).filter(|v| *v != 0);
        let geometry = match kind {
            1 => Geometry::Point(self.coordinate(little, dimensions, true)?),
            2 => Geometry::LineString(self.line(little, dimensions)?),
            3 => {
                let n = self.count(little, 4)?;
                let mut rings = Vec::new();
                rings.try_reserve_exact(n)?;
                for _ in 0..n { rings.push(self.line(little, dimensions)?); }
                Geometry::Polygon(rings)
            }
            4..=6 => {
                let n = self.count(little, 5)?;
                let mut points = Vec::new();
                let mut lines = Vec::new();
                let mut polygons = Vec::new();
                for _ in 0..n {
                    let child = self.geometry(depth + 1, Some((dimensions, srid)))?;
                    if let (Some(a), Some(b)) = (srid, child.srid) { ensure!(a == b, "conflicting SRIDs in WKB"); }
                    srid = srid.or(child.srid);
                    match (kind, child.geometry) {
                        (4, Geometry::Point(Some(p))) => points.push(p),
                        (4, Geometry::Point(None)) => bail!("empty Point members in MultiPoint cannot be represented in TopoBuf 0.2"),
                        (5, Geometry::LineString(p)) => lines.push(p),
                        (6, Geometry::Polygon(p)) => polygons.push(p),
                        _ => bail!("wrong child geometry type in WKB multi-geometry"),
                    }
                }
                match kind { 4 => Geometry::MultiPoint(points), 5 => Geometry::MultiLineString(lines), _ => Geometry::MultiPolygon(polygons) }
            }
            7 => bail!("GeometryCollection is not part of TopoBuf 0.2; split explicitly before conversion"),
            _ => bail!("unsupported WKB geometry type {kind}; curves/TIN/surfaces are not linearized implicitly"),
        };
        Ok(WkbGeometry {
            geometry,
            dimensions,
            srid,
        })
    }
}

pub fn decode(bytes: &[u8], limits: &Limits) -> Result<WkbGeometry> {
    ensure!(
        bytes.len() <= limits.max_input_bytes,
        "WKB input byte limit exceeded"
    );
    let mut p = Parser {
        bytes,
        pos: 0,
        points: 0,
        members: 0,
        limits,
    };
    let value = p.geometry(0, None)?;
    ensure!(p.pos == bytes.len(), "trailing bytes after WKB geometry");
    validate_geometry(&value.geometry, value.dimensions, limits)?;
    Ok(value)
}

pub fn decode_hex(text: &str, limits: &Limits) -> Result<WkbGeometry> {
    let s = text.trim();
    let s = s
        .strip_prefix("\\x")
        .or_else(|| s.strip_prefix("0x"))
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    ensure!(
        s.len().is_multiple_of(2) && s.len() / 2 <= limits.max_input_bytes,
        "invalid or oversized WKB hex input"
    );
    decode(&hex::decode(s).context("invalid WKB hex")?, limits)
}

pub fn encode(value: &WkbGeometry, dialect: Dialect, endian: Endian) -> Result<Vec<u8>> {
    encode_ref(
        &value.geometry,
        value.dimensions,
        value.srid,
        dialect,
        endian,
    )
}
/// Encode borrowed geometry without cloning multipart coordinate arrays.
pub fn encode_ref(
    geometry: &Geometry,
    dimensions: u32,
    srid: Option<u32>,
    dialect: Dialect,
    endian: Endian,
) -> Result<Vec<u8>> {
    validate_geometry(geometry, dimensions, &Limits::default())?;
    let mut out = Vec::new();
    write_geometry(&mut out, geometry, dimensions, srid, dialect, endian)?;
    Ok(out)
}

fn write_u32(out: &mut Vec<u8>, v: u32, e: Endian) {
    out.extend_from_slice(&match e {
        Endian::Little => v.to_le_bytes(),
        Endian::Big => v.to_be_bytes(),
    });
}
fn write_f64(out: &mut Vec<u8>, v: f64, e: Endian) {
    out.extend_from_slice(&match e {
        Endian::Little => v.to_le_bytes(),
        Endian::Big => v.to_be_bytes(),
    });
}
fn count(out: &mut Vec<u8>, n: usize, e: Endian) -> Result<()> {
    write_u32(out, n.try_into().context("WKB count exceeds uint32")?, e);
    Ok(())
}
fn coordinate(out: &mut Vec<u8>, p: &Coord, d: u32, e: Endian) {
    for v in &p[..d as usize] {
        write_f64(out, *v, e);
    }
}
fn line(out: &mut Vec<u8>, p: &[Coord], d: u32, e: Endian) -> Result<()> {
    count(out, p.len(), e)?;
    for p in p {
        coordinate(out, p, d, e);
    }
    Ok(())
}
fn write_header(
    out: &mut Vec<u8>,
    mut kind: u32,
    d: u32,
    srid: Option<u32>,
    dialect: Dialect,
    e: Endian,
) {
    out.push(if e == Endian::Little { 1 } else { 0 });
    if dialect == Dialect::Ewkb {
        if d == 3 {
            kind |= 0x8000_0000;
        }
        if srid.is_some() {
            kind |= 0x2000_0000;
        }
    } else if d == 3 {
        kind += 1000;
    }
    write_u32(out, kind, e);
    if dialect == Dialect::Ewkb {
        if let Some(s) = srid {
            write_u32(out, s, e);
        }
    }
}

fn write_geometry(
    out: &mut Vec<u8>,
    g: &Geometry,
    d: u32,
    srid: Option<u32>,
    dialect: Dialect,
    e: Endian,
) -> Result<()> {
    let kind: u32 = match g {
        Geometry::Point(_) => 1,
        Geometry::LineString(_) => 2,
        Geometry::Polygon(_) => 3,
        Geometry::MultiPoint(_) => 4,
        Geometry::MultiLineString(_) => 5,
        Geometry::MultiPolygon(_) => 6,
    };
    write_header(out, kind, d, srid, dialect, e);
    match g {
        Geometry::Point(p) => coordinate(out, &p.unwrap_or([f64::NAN; 3]), d, e),
        Geometry::LineString(p) => line(out, p, d, e)?,
        Geometry::Polygon(p) => {
            count(out, p.len(), e)?;
            for p in p {
                line(out, p, d, e)?;
            }
        }
        Geometry::MultiPoint(p) => {
            count(out, p.len(), e)?;
            for p in p {
                write_geometry(out, &Geometry::Point(Some(*p)), d, None, dialect, e)?;
            }
        }
        Geometry::MultiLineString(p) => {
            count(out, p.len(), e)?;
            for p in p {
                write_header(out, 2, d, None, dialect, e);
                line(out, p, d, e)?;
            }
        }
        Geometry::MultiPolygon(p) => {
            count(out, p.len(), e)?;
            for p in p {
                write_header(out, 3, d, None, dialect, e);
                count(out, p.len(), e)?;
                for ring in p {
                    line(out, ring, d, e)?;
                }
            }
        }
    }
    Ok(())
}

/// Convert a batch of WKB/EWKB geometries without a GeoJSON intermediate.
/// Plain WKB needs an explicit SRID if CRS metadata is required.
pub fn to_dataset<'a>(
    geometries: impl IntoIterator<Item = &'a [u8]>,
    name: &str,
    srid_hint: Option<u32>,
    limits: &Limits,
) -> Result<Dataset> {
    let mut ds = Dataset {
        source_srid: srid_hint,
        ..Dataset::default()
    };
    let mut dimensions = None;
    for bytes in geometries {
        ensure!(
            ds.feature_count() < limits.max_features,
            "WKB batch feature limit exceeded"
        );
        let g = decode(bytes, limits)?;
        if let Some(d) = dimensions {
            ensure!(d == g.dimensions, "mixed WKB dimensions");
        }
        dimensions = Some(g.dimensions);
        ds.dimensions = g.dimensions;
        if let (Some(a), Some(b)) = (ds.source_srid, g.srid) {
            ensure!(a == b, "conflicting WKB SRIDs; reproject explicitly");
        }
        ds.source_srid = ds.source_srid.or(g.srid);
        let kind = g.geometry.kind();
        if let Some(layer) = ds.layers.iter_mut().find(|l| l.geometry_type == kind) {
            layer.features.push(Feature::new(g.geometry));
        } else {
            ds.layers.push(Layer {
                name: format!("{name}/{}", kind_name(kind)?),
                geometry_type: kind,
                features: vec![Feature::new(g.geometry)],
            });
        }
    }
    if ds.layers.len() == 1 {
        ds.layers[0].name = name.to_owned();
    }
    ds.resolve_schemas(limits)?;
    Ok(ds)
}

pub fn to_topobuf(
    bytes: &[u8],
    srid_hint: Option<u32>,
    options: &crate::EncodeOptions,
) -> Result<Vec<u8>> {
    crate::encode(
        &to_dataset([bytes], "default", srid_hint, &options.limits)?,
        options,
    )
}
