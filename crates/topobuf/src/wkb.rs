//! Strict OGC/ISO WKB and PostGIS EWKB encoding and decoding.
//!
//! Supports `XY` and `XYZ` coordinates. Byte order is local to each child geometry.

use crate::{
    EncodeOptions, Error, Result,
    error::{ResultExt, bail, ensure},
    model::{
        Coord, Dataset, Dimensions, Feature, Geometry, GeometryKind, Layer, Limits,
        validate_geometry,
    },
};

const EWKB_BBOX: u32 = 0x1000_0000;
const EWKB_SRID: u32 = 0x2000_0000;
const EWKB_M: u32 = 0x4000_0000;
const EWKB_Z: u32 = 0x8000_0000;
const EWKB_FLAG_MASK: u32 = 0xE000_0000;
const TYPE_MASK: u32 = 0x0FFF_FFFF;
const ISO_DIM_STRIDE: u32 = 1000;

/// Decoded WKB/EWKB geometry paired with its dimensionality and optional SRID.
#[derive(Debug, Clone, PartialEq)]
pub struct WkbGeometry {
    /// Decoded vector geometry.
    pub geometry: Geometry,
    /// Coordinate dimensionality (`XY` or `XYZ`).
    pub dimensions: Dimensions,
    /// Optional embedded SRID (zero SRIDs are omitted during decoding).
    pub srid: Option<u32>,
}

/// Byte order used when encoding WKB/EWKB binary payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    /// Little-endian (`NDR`).
    Little,
    /// Big-endian (`XDR`).
    Big,
}

/// Wire dialect used when encoding WKB binary payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// OGC/ISO WKB (`Z` offset by `1000`, no inline SRID).
    Wkb,
    /// PostGIS EWKB (bitflags for `Z` and inline SRID).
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
        let slice = self.bytes.get(self.pos..end).context("truncated WKB")?;
        self.pos = end;
        slice
            .try_into()
            .ok()
            .ok_or_else(|| Error::format("truncated WKB field"))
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
        dimensions: Dimensions,
        empty_point: bool,
    ) -> Result<Option<Coord>> {
        self.points += 1;
        ensure!(
            self.points <= self.limits.max_coordinates,
            "WKB coordinate limit exceeded"
        );
        let dims = dimensions.as_usize();
        let mut p = [0.0; 3];
        for value in &mut p[..dims] {
            *value = self.f64(little)?;
        }
        if empty_point && p[..dims].iter().all(|v| v.is_nan()) {
            return Ok(None);
        }
        ensure!(
            p[..dims].iter().all(|v| v.is_finite()),
            "invalid non-finite WKB coordinate"
        );
        Ok(Some(p))
    }

    fn required_coordinate(&mut self, little: bool, dimensions: Dimensions) -> Result<Coord> {
        self.coordinate(little, dimensions, false)?
            .ok_or_else(|| Error::format("unexpected empty coordinate"))
    }

    fn line(&mut self, little: bool, dimensions: Dimensions) -> Result<Vec<Coord>> {
        let n = self.count(little, dimensions.as_usize() * 8)?;
        let mut p = Vec::new();
        p.try_reserve_exact(n)?;
        for _ in 0..n {
            p.push(self.required_coordinate(little, dimensions)?);
        }
        Ok(p)
    }

    fn geometry(
        &mut self,
        depth: usize,
        parent: Option<(Dimensions, Option<u32>)>,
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
        ensure!(code & EWKB_BBOX == 0, "EWKB BBOX flag is not supported");
        let flags = code & EWKB_FLAG_MASK;
        let raw = code & TYPE_MASK;
        let (kind, dimensions) = if flags != 0 {
            ensure!(
                raw < ISO_DIM_STRIDE,
                "mixed ISO and EWKB dimensional encodings"
            );
            ensure!(
                code & EWKB_M == 0,
                "M and ZM coordinates are not supported; no ordinates were dropped"
            );
            (
                raw,
                if code & EWKB_Z != 0 {
                    Dimensions::Xyz
                } else {
                    Dimensions::Xy
                },
            )
        } else {
            let dim_code = raw / ISO_DIM_STRIDE;
            ensure!(
                dim_code <= 1,
                "M/ZM or unknown ISO WKB dimensional encoding"
            );
            (
                raw % ISO_DIM_STRIDE,
                if dim_code == 1 {
                    Dimensions::Xyz
                } else {
                    Dimensions::Xy
                },
            )
        };
        let explicit_srid = if code & EWKB_SRID != 0 {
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
                for _ in 0..n {
                    rings.push(self.line(little, dimensions)?);
                }
                Geometry::Polygon(rings)
            }
            4 => {
                let n = self.count(little, 5)?;
                let mut points = Vec::new();
                points.try_reserve_exact(n)?;
                for _ in 0..n {
                    let child = self.geometry(depth + 1, Some((dimensions, srid)))?;
                    if let (Some(a), Some(b)) = (srid, child.srid) {
                        ensure!(a == b, "conflicting SRIDs in WKB");
                    }
                    srid = srid.or(child.srid);
                    match child.geometry {
                        Geometry::Point(Some(p)) => points.push(p),
                        Geometry::Point(None) => bail!(
                            "empty Point members in MultiPoint cannot be represented in TopoBuf 0.2"
                        ),
                        _ => bail!("wrong child geometry type in WKB multi-geometry"),
                    }
                }
                Geometry::MultiPoint(points)
            }
            5 => {
                let n = self.count(little, 5)?;
                let mut lines = Vec::new();
                lines.try_reserve_exact(n)?;
                for _ in 0..n {
                    let child = self.geometry(depth + 1, Some((dimensions, srid)))?;
                    if let (Some(a), Some(b)) = (srid, child.srid) {
                        ensure!(a == b, "conflicting SRIDs in WKB");
                    }
                    srid = srid.or(child.srid);
                    match child.geometry {
                        Geometry::LineString(p) => lines.push(p),
                        _ => bail!("wrong child geometry type in WKB multi-geometry"),
                    }
                }
                Geometry::MultiLineString(lines)
            }
            6 => {
                let n = self.count(little, 5)?;
                let mut polygons = Vec::new();
                polygons.try_reserve_exact(n)?;
                for _ in 0..n {
                    let child = self.geometry(depth + 1, Some((dimensions, srid)))?;
                    if let (Some(a), Some(b)) = (srid, child.srid) {
                        ensure!(a == b, "conflicting SRIDs in WKB");
                    }
                    srid = srid.or(child.srid);
                    match child.geometry {
                        Geometry::Polygon(p) => polygons.push(p),
                        _ => bail!("wrong child geometry type in WKB multi-geometry"),
                    }
                }
                Geometry::MultiPolygon(polygons)
            }
            7 => bail!(
                "GeometryCollection is not part of TopoBuf 0.2; split explicitly before conversion"
            ),
            _ => bail!(
                "unsupported WKB geometry type {kind}; curves/TIN/surfaces are not linearized implicitly"
            ),
        };
        Ok(WkbGeometry {
            geometry,
            dimensions,
            srid,
        })
    }
}

/// Decodes a single strict WKB or EWKB byte slice.
///
/// # Errors
///
/// Returns an error if input exceeds `limits`, contains unsupported geometry/dimension flags,
/// has trailing bytes, or violates geometry validation rules.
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

/// Decodes a hex-encoded WKB or EWKB string, accepting optional `\x`, `0x`, or `0X` prefixes.
///
/// # Errors
///
/// Returns an error if `text` is invalid/oversized hex or fails [`decode`].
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

/// Encodes a [`WkbGeometry`] using the requested dialect and byte order.
///
/// # Errors
///
/// Returns an error if the geometry fails validation or element counts exceed `u32::MAX`.
pub fn encode(value: &WkbGeometry, dialect: Dialect, endian: Endian) -> Result<Vec<u8>> {
    encode_ref(
        &value.geometry,
        value.dimensions,
        value.srid,
        dialect,
        endian,
    )
}

/// Encodes a borrowed geometry without cloning multipart coordinate arrays.
///
/// # Errors
///
/// Returns an error if the geometry fails validation or element counts exceed `u32::MAX`.
pub fn encode_ref(
    geometry: &Geometry,
    dimensions: Dimensions,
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

fn coordinate(out: &mut Vec<u8>, p: &Coord, d: Dimensions, e: Endian) {
    for v in &p[..d.as_usize()] {
        write_f64(out, *v, e);
    }
}

fn line(out: &mut Vec<u8>, p: &[Coord], d: Dimensions, e: Endian) -> Result<()> {
    count(out, p.len(), e)?;
    for p in p {
        coordinate(out, p, d, e);
    }
    Ok(())
}

fn write_header(
    out: &mut Vec<u8>,
    mut kind: u32,
    d: Dimensions,
    srid: Option<u32>,
    dialect: Dialect,
    e: Endian,
) {
    out.push(u8::from(e == Endian::Little));
    if dialect == Dialect::Ewkb {
        if d == Dimensions::Xyz {
            kind |= EWKB_Z;
        }
        if srid.is_some() {
            kind |= EWKB_SRID;
        }
    } else if d == Dimensions::Xyz {
        kind += ISO_DIM_STRIDE;
    }
    write_u32(out, kind, e);
    if dialect == Dialect::Ewkb
        && let Some(s) = srid
    {
        write_u32(out, s, e);
    }
}

fn write_geometry(
    out: &mut Vec<u8>,
    g: &Geometry,
    d: Dimensions,
    srid: Option<u32>,
    dialect: Dialect,
    e: Endian,
) -> Result<()> {
    let kind: u32 = match g.kind() {
        GeometryKind::Point => 1,
        GeometryKind::LineString => 2,
        GeometryKind::Polygon => 3,
        GeometryKind::MultiPoint => 4,
        GeometryKind::MultiLineString => 5,
        GeometryKind::MultiPolygon => 6,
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

/// Converts a batch of WKB/EWKB geometries directly into a [`Dataset`].
///
/// Plain WKB requires `srid_hint` when CRS metadata is needed.
///
/// # Errors
///
/// Returns an error if geometries mix dimensions or SRIDs, exceed `limits`, or fail decoding.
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
                name: format!("{name}/{}", kind.as_str()),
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

/// Decodes a single WKB/EWKB geometry and encodes it as a TopoBuf byte vector.
///
/// # Errors
///
/// Returns an error if decoding, schema resolution, or TopoBuf encoding fails.
pub fn to_topobuf(
    bytes: &[u8],
    srid_hint: Option<u32>,
    options: &EncodeOptions,
) -> Result<Vec<u8>> {
    crate::encode(
        &to_dataset([bytes], "default", srid_hint, &options.limits)?,
        options,
    )
}
