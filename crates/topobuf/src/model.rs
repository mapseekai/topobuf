use crate::{Authority, LayerDefinition};
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub type Coord = [f64; 3];
/// Exact IEEE-754 binary64 bit patterns. Equality and hashing include signed zero.
pub type BitCoord = [u64; 3];
pub type Properties = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Geometry<C = Coord> {
    Point(Option<C>),
    MultiPoint(Vec<C>),
    LineString(Vec<C>),
    MultiLineString(Vec<Vec<C>>),
    Polygon(Vec<Vec<C>>),
    MultiPolygon(Vec<Vec<Vec<C>>>),
}

impl<C> Geometry<C> {
    pub fn kind(&self) -> i32 {
        match self {
            Self::Point(_) => 1,
            Self::MultiPoint(_) => 2,
            Self::LineString(_) => 3,
            Self::MultiLineString(_) => 4,
            Self::Polygon(_) => 5,
            Self::MultiPolygon(_) => 6,
        }
    }

    pub fn visit(&self, f: &mut impl FnMut(&C)) {
        match self {
            Self::Point(p) => {
                if let Some(p) = p {
                    f(p);
                }
            }
            Self::MultiPoint(p) | Self::LineString(p) => p.iter().for_each(f),
            Self::MultiLineString(p) | Self::Polygon(p) => p.iter().flatten().for_each(f),
            Self::MultiPolygon(p) => p.iter().flatten().flatten().for_each(f),
        }
    }

    pub fn coordinate_count(&self) -> usize {
        let mut count = 0;
        self.visit(&mut |_| count += 1);
        count
    }

    pub fn paths(&self) -> Vec<(&[C], bool)> {
        match self {
            Self::LineString(p) => vec![(p, false)],
            Self::MultiLineString(p) => p.iter().map(|p| (p.as_slice(), false)).collect(),
            Self::Polygon(p) => p.iter().map(|p| (p.as_slice(), true)).collect(),
            Self::MultiPolygon(p) => p.iter().flatten().map(|p| (p.as_slice(), true)).collect(),
            _ => vec![],
        }
    }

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

pub fn kind_name(kind: i32) -> Result<&'static str> {
    match kind {
        1 => Ok("Point"),
        2 => Ok("MultiPoint"),
        3 => Ok("LineString"),
        4 => Ok("MultiLineString"),
        5 => Ok("Polygon"),
        6 => Ok("MultiPolygon"),
        _ => bail!("unsupported geometry type {kind}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FeatureId {
    Unsigned(u64),
    Signed(i64),
    String(String),
}

impl FeatureId {
    pub fn from_json(v: &Value) -> Result<Option<Self>> {
        Ok(match v {
            Value::Null => None,
            Value::String(s) => Some(Self::String(s.clone())),
            Value::Number(n) if n.is_u64() => Some(Self::Unsigned(n.as_u64().unwrap())),
            Value::Number(n) if n.is_i64() => Some(Self::Signed(n.as_i64().unwrap())),
            _ => bail!("feature ID must be a string or an exact 64-bit integer"),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub id: Option<FeatureId>,
    pub geometry: Option<Geometry>,
    #[serde(default)]
    pub properties: Properties,
}

impl Feature {
    pub fn new(geometry: Geometry) -> Self {
        Self {
            id: None,
            geometry: Some(geometry),
            properties: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub geometry_type: i32,
    pub features: Vec<Feature>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dataset {
    pub name: String,
    pub dimensions: u32,
    pub srid: Option<u32>,
    #[serde(default)]
    pub wkt: String,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    #[serde(default)]
    pub schemas: BTreeMap<String, LayerDefinition>,
    #[serde(default)]
    pub source_srid: Option<u32>,
    #[serde(default)]
    pub authority: Option<Authority>,
}

impl Default for Dataset {
    fn default() -> Self {
        Self {
            name: String::new(),
            dimensions: 2,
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
    pub fn feature_count(&self) -> usize {
        self.layers.iter().map(|l| l.features.len()).sum()
    }

    pub fn validate(&self, limits: &Limits) -> Result<()> {
        ensure!(
            matches!(self.dimensions, 2 | 3),
            "dimensions must be XY or XYZ"
        );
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
            kind_name(layer.geometry_type)?;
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

pub fn extend_bounds(bounds: &mut Option<[Coord; 2]>, p: &Coord, dimensions: u32) {
    let b = bounds.get_or_insert([*p, *p]);
    for d in 0..dimensions as usize {
        b[0][d] = b[0][d].min(p[d]);
        b[1][d] = b[1][d].max(p[d]);
    }
}

pub fn validate_geometry(g: &Geometry, dimensions: u32, limits: &Limits) -> Result<()> {
    ensure!(matches!(dimensions, 2 | 3), "dimensions must be XY or XYZ");
    ensure!(
        g.coordinate_count() <= limits.max_coordinates,
        "coordinate limit exceeded"
    );
    let mut finite = true;
    g.visit(&mut |p| {
        finite &= p[..dimensions as usize].iter().all(|v| v.is_finite());
        finite &= dimensions != 2 || p[2] == 0.0;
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

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_input_bytes: usize,
    pub max_proto_bytes: usize,
    pub max_decoded_bytes: usize,
    pub max_features: usize,
    pub max_arcs: usize,
    pub max_coordinates: usize,
    pub max_expanded_coordinates: usize,
    pub max_strings: usize,
    pub max_chunks: usize,
    pub max_layers: usize,
    pub max_properties: usize,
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
