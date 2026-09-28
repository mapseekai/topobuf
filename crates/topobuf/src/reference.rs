//! Full CRS provenance and high-level schema preservation.
use crate::{proto, Dataset, Result};
use anyhow::ensure;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Authority {
    pub name: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerDefinition {
    pub id_type: i32,
    pub properties: Vec<proto::PropertySchema>,
}
impl From<&proto::LayerSchema> for LayerDefinition {
    fn from(s: &proto::LayerSchema) -> Self {
        Self {
            id_type: s.id_type,
            properties: s.properties.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpatialReference {
    pub epsg: Option<u32>,
    #[serde(default)]
    pub wkt: String,
    #[serde(default)]
    pub source_srid: Option<u32>,
    #[serde(default)]
    pub authority: Option<Authority>,
}
impl SpatialReference {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.epsg != Some(0) && self.source_srid != Some(0),
            "zero CRS identifiers must be omitted"
        );
        ensure!(
            self.epsg.is_none() || self.wkt.is_empty(),
            "use EPSG or WKT, not conflicting CRS definitions"
        );
        if let Some(a) = &self.authority {
            ensure!(
                !a.name.is_empty() && !a.code.is_empty(),
                "CRS authority name/code must both be nonempty"
            );
            if let Some(epsg) = self.epsg {
                ensure!(
                    a.name.eq_ignore_ascii_case("EPSG") && a.code == epsg.to_string(),
                    "authority conflicts with EPSG definition"
                );
            }
        }
        Ok(())
    }
    pub fn from_proto(value: Option<&proto::Crs>) -> Result<Self> {
        let Some(v) = value else {
            return Ok(Self::default());
        };
        ensure!(
            v.authority.is_empty() == v.authority_code.is_empty(),
            "incomplete CRS authority"
        );
        let reference = Self {
            epsg: (v.epsg != 0).then_some(v.epsg),
            wkt: v.wkt.clone(),
            source_srid: v.source_srid,
            authority: (!v.authority.is_empty()).then(|| Authority {
                name: v.authority.clone(),
                code: v.authority_code.clone(),
            }),
        };
        reference.validate()?;
        Ok(reference)
    }
    pub fn to_proto(&self) -> Result<Option<proto::Crs>> {
        self.validate()?;
        if self == &Self::default() {
            return Ok(None);
        }
        Ok(Some(proto::Crs {
            epsg: self.epsg.unwrap_or(0),
            wkt: self.wkt.clone(),
            source_srid: self.source_srid,
            authority: self
                .authority
                .as_ref()
                .map_or_else(String::new, |a| a.name.clone()),
            authority_code: self
                .authority
                .as_ref()
                .map_or_else(String::new, |a| a.code.clone()),
        }))
    }
    /// EWKB export uses the original database identifier when one is available.
    pub fn ewkb_srid(&self) -> Option<u32> {
        self.source_srid.or(self.epsg)
    }
}
impl Dataset {
    /// `Dataset.srid` is the explicitly known EPSG code, not an arbitrary EWKB SRID.
    pub fn reference(&self) -> SpatialReference {
        SpatialReference {
            epsg: self.srid,
            wkt: self.wkt.clone(),
            source_srid: self.source_srid,
            authority: self.authority.clone(),
        }
    }
    pub fn set_reference(&mut self, reference: SpatialReference) -> Result<()> {
        reference.validate()?;
        self.srid = reference.epsg;
        self.wkt = reference.wkt;
        self.source_srid = reference.source_srid;
        self.authority = reference.authority;
        Ok(())
    }
    /// Materialize inferred definitions once. Existing explicit definitions are retained.
    pub fn resolve_schemas(&mut self, limits: &crate::Limits) -> Result<()> {
        self.schemas = crate::columns::schemas(self, limits)?
            .iter()
            .map(|s| (s.name.clone(), LayerDefinition::from(s)))
            .collect();
        Ok(())
    }
}
