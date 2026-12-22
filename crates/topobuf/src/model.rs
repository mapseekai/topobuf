//! Core in-memory geometry, feature, layer, and dataset types.

use crate::{
    Authority, LayerDefinition,
    error::{Result, bail, ensure},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

/// Coordinate tuple ordered `[x, y, z]`. For [`Dimensions::Xy`], `z` is `0.0`.
pub type Coord = [f64; 3];
/// Exact IEEE-754 binary64 bit patterns. Equality and hashing include signed zero.
pub type BitCoord = [u64; 3];
/// Flat feature property map.
pub type Properties = BTreeMap<String, Value>;

/// Coordinate dimensionality supported by TopoBuf 0.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum Dimensions {
    /// Two-dimensional `(X, Y)` coordinates.
    Xy = 2,
    /// Three-dimensional `(X, Y, Z)` coordinates.
    Xyz = 3,
}

impl Dimensions {
    /// Returns the numeric coordinate axis count (`2` or `3`).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    /// Returns the numeric coordinate axis count as `usize`.
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self as usize
    }
}

impl TryFrom<u32> for Dimensions {
    type Error = crate::Error;

    fn try_from(value: u32) -> Result<Self> {
        match value {
            2 => Ok(Self::Xy),
            3 => Ok(Self::Xyz),
            _ => bail!("dimensions must be 2 (XY) or 3 (XYZ), got {value}"),
        }
    }
}

impl fmt::Display for Dimensions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Xy => "XY",
            Self::Xyz => "XYZ",
        })
    }
}

impl Serialize for Dimensions {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.as_u32())
    }
}

impl<'de> Deserialize<'de> for Dimensions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = u32::deserialize(deserializer)?;
        Self::try_from(value).map_err(D::Error::custom)
    }
}

/// Geometry type discriminant shared by layers, WKB, and protobuf schemas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum GeometryKind {
    /// Single point or empty point.
    Point = 1,
    /// Collection of non-empty points.
    MultiPoint = 2,
    /// Single linestring.
    LineString = 3,
    /// Collection of linestrings.
    MultiLineString = 4,
    /// Single polygon with exterior and optional interior rings.
    Polygon = 5,
    /// Collection of polygons.
    MultiPolygon = 6,
}

impl GeometryKind {
    /// Returns the wire integer discriminant (`1..=6`).
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    /// Returns the canonical GeoJSON geometry type name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Point => "Point",
            Self::MultiPoint => "MultiPoint",
            Self::LineString => "LineString",
            Self::MultiLineString => "MultiLineString",
            Self::Polygon => "Polygon",
            Self::MultiPolygon => "MultiPolygon",
        }
    }
}

impl TryFrom<i32> for GeometryKind {
    type Error = crate::Error;

    fn try_from(value: i32) -> Result<Self> {
        match value {
            1 => Ok(Self::Point),
            2 => Ok(Self::MultiPoint),
            3 => Ok(Self::LineString),
            4 => Ok(Self::MultiLineString),
            5 => Ok(Self::Polygon),
            6 => Ok(Self::MultiPolygon),
            _ => bail!("unsupported geometry type {value}"),
        }
    }
}

impl FromStr for GeometryKind {
    type Err = crate::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.to_ascii_lowercase().as_str() {
            "point" => Ok(Self::Point),
            "multipoint" => Ok(Self::MultiPoint),
            "linestring" => Ok(Self::LineString),
            "multilinestring" => Ok(Self::MultiLineString),
            "polygon" => Ok(Self::Polygon),
            "multipolygon" => Ok(Self::MultiPolygon),
            _ => bail!(
                "geometry type must be point, multipoint, linestring, multilinestring, polygon, or multipolygon"
            ),
        }
    }
}

impl fmt::Display for GeometryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for GeometryKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.as_i32())
    }
}

impl<'de> Deserialize<'de> for GeometryKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = i32::deserialize(deserializer)?;
        Self::try_from(value).map_err(D::Error::custom)
    }
}

/// Feature identifier column storage type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum IdKind {
    /// No explicit IDs; rows are identified implicitly by index.
    Implicit = 0,
    /// Unsigned 64-bit integer IDs.
    Uint64 = 1,
    /// Dictionary-encoded UTF-8 string IDs.
    String = 2,
    /// Signed 64-bit integer IDs.
    Int64 = 3,
}

impl IdKind {
    /// Returns the wire integer discriminant (`0..=3`).
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

impl TryFrom<i32> for IdKind {
    type Error = crate::Error;

    fn try_from(value: i32) -> Result<Self> {
        match value {
            0 => Ok(Self::Implicit),
            1 => Ok(Self::Uint64),
            2 => Ok(Self::String),
            3 => Ok(Self::Int64),
            _ => bail!("unsupported ID type {value}"),
        }
    }
}

impl Serialize for IdKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.as_i32())
    }
}

impl<'de> Deserialize<'de> for IdKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let value = i32::deserialize(deserializer)?;
        Self::try_from(value).map_err(D::Error::custom)
    }
}

/// Vector geometry parameterized by its coordinate representation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Geometry<C = Coord> {
    /// Single point (`None` represents `POINT EMPTY`).
    Point(Option<C>),
    /// Sequence of points.
    MultiPoint(Vec<C>),
    /// Sequence of vertices forming one line.
    LineString(Vec<C>),
    /// Sequence of linestrings.
    MultiLineString(Vec<Vec<C>>),
    /// Exterior ring followed by zero or more interior rings.
    Polygon(Vec<Vec<C>>),
    /// Sequence of polygons.
    MultiPolygon(Vec<Vec<Vec<C>>>),
}

impl<C> Geometry<C> {
    /// Returns the [`GeometryKind`] discriminant for this geometry.
    #[must_use]
    pub const fn kind(&self) -> GeometryKind {
        match self {
            Self::Point(_) => GeometryKind::Point,
            Self::MultiPoint(_) => GeometryKind::MultiPoint,
            Self::LineString(_) => GeometryKind::LineString,
            Self::MultiLineString(_) => GeometryKind::MultiLineString,
            Self::Polygon(_) => GeometryKind::Polygon,
            Self::MultiPolygon(_) => GeometryKind::MultiPolygon,
        }
    }

    /// Calls `f` on every coordinate stored in this geometry in order.
    pub fn visit(&self, f: &mut impl FnMut(&C)) {
        match self {
            Self::Point(p) => {
                if let Some(p) = p {
                    f(p);
                }
            }
            Self::MultiPoint(p) | Self::LineString(p) => {
                for coord in p {
                    f(coord);
                }
            }
            Self::MultiLineString(p) | Self::Polygon(p) => {
                for part in p {
                    for coord in part {
                        f(coord);
                    }
                }
            }
            Self::MultiPolygon(p) => {
                for polygon in p {
                    for ring in polygon {
                        for coord in ring {
                            f(coord);
                        }
                    }
                }
            }
        }
    }

    /// Counts all coordinates stored in this geometry.
    #[must_use]
    pub fn coordinate_count(&self) -> usize {
        let mut count = 0;
        self.visit(&mut |_| count += 1);
        count
    }

    /// Returns borrowed linear or ring paths paired with `is_ring`.
    #[must_use]
    pub fn paths(&self) -> Vec<(&[C], bool)> {
        match self {
            Self::LineString(p) => vec![(p, false)],
            Self::MultiLineString(p) => p.iter().map(|p| (p.as_slice(), false)).collect(),
            Self::Polygon(p) => p.iter().map(|p| (p.as_slice(), true)).collect(),
            Self::MultiPolygon(p) => p.iter().flatten().map(|p| (p.as_slice(), true)).collect(),
            _ => vec![],
        }
    }

    /// Maps every coordinate with a fallible conversion function.
    ///
    /// # Errors
    ///
    /// Returns the first error produced by `f`.
    pub fn try_map<D>(&self, f: &mut impl FnMut(&C) -> Result<D>) -> Result<Geometry<D>> {
        fn line<C, D>(p: &[C], f: &mut impl FnMut(&C) -> Result<D>) -> Result<Vec<D>> {
            p.iter().map(f).collect()
        }
        fn parts<C, D>(p: &[Vec<C>], f: &mut impl FnMut(&C) -> Result<D>) -> Result<Vec<Vec<D>>> {
            p.iter().map(|p| line(p, f)).collect()
        }
        Ok(match self {
            Self::Point(p) => Geometry::Point(p.as_ref().map(f).transpose()?),
            Self::MultiPoint(p) => Geometry::MultiPoint(line(p, f)?),
            Self::LineString(p) => Geometry::LineString(line(p, f)?),
            Self::MultiLineString(p) => Geometry::MultiLineString(parts(p, f)?),
            Self::Polygon(p) => Geometry::Polygon(parts(p, f)?),
            Self::MultiPolygon(p) => {
                Geometry::MultiPolygon(p.iter().map(|p| parts(p, f)).collect::<Result<_>>()?)
            }
        })
    }
}

/// External identifier attached to a [`Feature`].
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FeatureId {
    /// Non-negative 64-bit integer identifier.
    Unsigned(u64),
    /// Signed 64-bit integer identifier.
    Signed(i64),
    /// UTF-8 string identifier.
    String(String),
}

impl FeatureId {
    /// Parses a JSON value into an optional [`FeatureId`].
    ///
    /// # Errors
    ///
    /// Returns an error if `v` is not `null`, a string, or an exact 64-bit integer.
    pub fn from_json(v: &Value) -> Result<Option<Self>> {
        Ok(match v {
            Value::Null => None,
            Value::String(s) => Some(Self::String(s.clone())),
            Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    Some(Self::Unsigned(u))
                } else if let Some(i) = n.as_i64() {
                    Some(Self::Signed(i))
                } else {
                    bail!("feature ID must be a string or an exact 64-bit integer");
                }
            }
            _ => bail!("feature ID must be a string or an exact 64-bit integer"),
        })
    }
}

/// Single vector feature inside a [`Layer`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    /// Optional external feature identifier.
    pub id: Option<FeatureId>,
    /// Optional geometry (`None` represents a SQL/GeoJSON `NULL` geometry).
    pub geometry: Option<Geometry>,
    /// Flat key-value feature attributes.
    #[serde(default)]
    pub properties: Properties,
}

impl Feature {
    /// Creates a feature with `geometry`, no ID, and empty properties.
    #[must_use]
    pub fn new(geometry: Geometry) -> Self {
        Self {
            id: None,
            geometry: Some(geometry),
            properties: BTreeMap::new(),
        }
    }
}

/// Homogeneous layer of features sharing one [`GeometryKind`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    /// Unique layer name within its [`Dataset`].
    pub name: String,
    /// Required geometry kind for every non-null feature in this layer.
    pub geometry_type: GeometryKind,
    /// Ordered features in this layer.
    pub features: Vec<Feature>,
}

/// In-memory TopoBuf dataset containing layers, schemas, and CRS provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    /// Dataset name.
    pub name: String,
    /// Coordinate dimensionality (`XY` or `XYZ`).
    pub dimensions: Dimensions,
    /// Known EPSG code, when explicitly established.
    pub srid: Option<u32>,
    /// WKT CRS definition when no EPSG code is assigned.
    #[serde(default)]
    pub wkt: String,
    /// Ordered layers belonging to this dataset.
    pub layers: Vec<Layer>,
    /// Arbitrary dataset-level string metadata.
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    /// Explicit or resolved layer schemas keyed by layer name.
    #[serde(default)]
    pub schemas: BTreeMap<String, LayerDefinition>,
    /// Original database-local SRID preserved from EWKB/PostGIS sources.
    #[serde(default)]
    pub source_srid: Option<u32>,
    /// Optional CRS authority name and code.
    #[serde(default)]
    pub authority: Option<Authority>,
}

impl Default for Dataset {
    fn default() -> Self {
        Self {
            name: String::new(),
            dimensions: Dimensions::Xy,
            srid: None,
            wkt: String::new(),
            layers: vec![],
            metadata: BTreeMap::new(),
            schemas: BTreeMap::new(),
            source_srid: None,
            authority: None,
        }
    }
}

impl Dataset {
    /// Returns the total number of features across all layers.
    #[must_use]
    pub fn feature_count(&self) -> usize {
        self.layers.iter().map(|l| l.features.len()).sum()
    }

    /// Validates dimensions, CRS provenance, schemas, layer homogeneity, and geometry rules.
    ///
    /// # Errors
    ///
    /// Returns an error when any invariant or configured [`Limits`] threshold is violated.
    pub fn validate(&self, limits: &Limits) -> Result<()> {
        ensure!(
            self.layers.len() <= limits.max_layers,
            "layer limit exceeded"
        );
        self.reference().validate()?;
        ensure!(
            self.schemas
                .keys()
                .all(|name| self.layers.iter().any(|l| &l.name == name)),
            "schema refers to an absent layer"
        );
        let mut names = BTreeSet::new();
        for layer in &self.layers {
            ensure!(
                names.insert(&layer.name),
                "duplicate layer name: {}",
                layer.name
            );
            for feature in &layer.features {
                if let Some(g) = &feature.geometry {
                    ensure!(
                        g.kind() == layer.geometry_type,
                        "heterogeneous layer: {}",
                        layer.name
                    );
                    validate_geometry(g, self.dimensions, limits)?;
                }
                ensure!(
                    feature.properties.len() <= limits.max_properties,
                    "property limit exceeded"
                );
                for v in feature.properties.values() {
                    ensure!(
                        !v.is_array() && !v.is_object(),
                        "nested properties require an explicit application conversion"
                    );
                }
            }
        }
        Ok(())
    }

    /// Computes the bounding box `[min, max]` over all present coordinates in this dataset.
    #[must_use]
    pub fn bounds(&self) -> Option<[Coord; 2]> {
        let mut result: Option<[Coord; 2]> = None;
        for layer in &self.layers {
            for feature in &layer.features {
                if let Some(g) = &feature.geometry {
                    g.visit(&mut |p| extend_bounds(&mut result, p, self.dimensions));
                }
            }
        }
        result
    }
}

/// Expands `bounds` to include coordinate `p` across `dimensions`.
pub(crate) fn extend_bounds(bounds: &mut Option<[Coord; 2]>, p: &Coord, dimensions: Dimensions) {
    let b = bounds.get_or_insert([*p, *p]);
    for d in 0..dimensions.as_usize() {
        b[0][d] = b[0][d].min(p[d]);
        b[1][d] = b[1][d].max(p[d]);
    }
}

/// Validates coordinate finiteness, dimensionality, closure, and coordinate budget.
///
/// # Errors
///
/// Returns an error if the geometry exceeds `limits.max_coordinates`, contains non-finite
/// values or nonzero Z in XY mode, or has unclosed/short rings or single-point lines.
pub fn validate_geometry(g: &Geometry, dimensions: Dimensions, limits: &Limits) -> Result<()> {
    ensure!(
        g.coordinate_count() <= limits.max_coordinates,
        "coordinate limit exceeded"
    );
    let mut finite = true;
    let dims = dimensions.as_usize();
    g.visit(&mut |p| {
        finite &= p[..dims].iter().all(|v| v.is_finite());
        finite &= dimensions != Dimensions::Xy || p[2] == 0.0;
    });
    ensure!(
        finite,
        "non-finite coordinates or nonzero Z in an XY dataset"
    );
    for (p, ring) in g.paths() {
        if ring {
            ensure!(
                p.len() >= 4,
                "nonempty polygon rings require at least four positions"
            );
            ensure!(p.first() == p.last(), "polygon ring is not closed");
        } else {
            ensure!(
                p.is_empty() || p.len() >= 2,
                "LineString requires zero or at least two positions"
            );
        }
    }
    // Empty children in MultiLineString and MultiPolygon are deliberately preserved.
    Ok(())
}

/// Resource budgets enforced during encoding, decoding, and validation.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Maximum input or in-memory encoded file size in bytes.
    pub max_input_bytes: usize,
    /// Maximum encoded or decoded protobuf message size in bytes.
    pub max_proto_bytes: usize,
    /// Maximum estimated decoded memory footprint in bytes.
    pub max_decoded_bytes: usize,
    /// Maximum number of features allowed in a dataset or batch.
    pub max_features: usize,
    /// Maximum number of unique arcs allowed in a chunk.
    pub max_arcs: usize,
    /// Maximum number of coordinates in a geometry or chunk arc table.
    pub max_coordinates: usize,
    /// Maximum number of expanded coordinates across referenced arcs.
    pub max_expanded_coordinates: usize,
    /// Maximum number of dictionary strings in a chunk.
    pub max_strings: usize,
    /// Maximum number of chunks in a file.
    pub max_chunks: usize,
    /// Maximum number of layers in a dataset.
    pub max_layers: usize,
    /// Maximum number of properties per feature or layer schema.
    pub max_properties: usize,
    /// Maximum nesting depth for protobuf and WKB decoders.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_input_bytes: 256 * 1024 * 1024,
            max_proto_bytes: 32 * 1024 * 1024,
            max_decoded_bytes: 512 * 1024 * 1024,
            max_features: 1_000_000,
            max_arcs: 1_000_000,
            max_coordinates: 4_000_000,
            max_expanded_coordinates: 8_000_000,
            max_strings: 1_000_000,
            max_chunks: 1_000_000,
            max_layers: 4096,
            max_properties: 1024,
            max_depth: 16,
        }
    }
}
