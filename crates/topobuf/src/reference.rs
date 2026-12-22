//! Full CRS provenance and high-level schema preservation.

use crate::{Dataset, IdKind, Limits, Result, error::ensure, proto};
use serde::{Deserialize, Serialize};

/// Authority name and code identifying a coordinate reference system.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Authority {
    /// Authority namespace (for example `"EPSG"`).
    pub name: String,
    /// Authority-specific CRS code (for example `"4326"`).
    pub code: String,
}

/// Declared schema for a single layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerDefinition {
    /// Feature ID column encoding kind.
    pub id_type: IdKind,
    /// Ordered property column schemas.
    pub properties: Vec<proto::PropertySchema>,
}

impl TryFrom<&proto::LayerSchema> for LayerDefinition {
    type Error = crate::Error;

    fn try_from(s: &proto::LayerSchema) -> Result<Self> {
        Ok(Self {
            id_type: IdKind::try_from(s.id_type)?,
            properties: s.properties.clone(),
        })
    }
}

#[derive(Deserialize)]
struct RawSpatialReference {
    #[serde(default)]
    epsg: Option<u32>,
    #[serde(default)]
    wkt: String,
    #[serde(default)]
    source_srid: Option<u32>,
    #[serde(default)]
    authority: Option<Authority>,
}

/// Validated coordinate reference system provenance.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawSpatialReference")]
pub struct SpatialReference {
    epsg: Option<u32>,
    #[serde(default)]
    wkt: String,
    #[serde(default)]
    source_srid: Option<u32>,
    #[serde(default)]
    authority: Option<Authority>,
}

impl TryFrom<RawSpatialReference> for SpatialReference {
    type Error = crate::Error;

    fn try_from(raw: RawSpatialReference) -> Result<Self> {
        Self::new(raw.epsg, raw.wkt, raw.source_srid, raw.authority)
    }
}

impl SpatialReference {
    /// Constructs and validates a [`SpatialReference`].
    ///
    /// # Errors
    ///
    /// Returns an error if `epsg` or `source_srid` is `Some(0)`, if both `epsg` and `wkt`
    /// are populated, or if `authority` is incomplete or conflicts with `epsg`.
    pub fn new(
        epsg: Option<u32>,
        wkt: String,
        source_srid: Option<u32>,
        authority: Option<Authority>,
    ) -> Result<Self> {
        let reference = Self {
            epsg,
            wkt,
            source_srid,
            authority,
        };
        reference.validate()?;
        Ok(reference)
    }

    /// Returns the explicit EPSG code, if known.
    #[must_use]
    pub const fn epsg(&self) -> Option<u32> {
        self.epsg
    }

    /// Returns the WKT CRS definition, or an empty string if unset.
    #[must_use]
    pub fn wkt(&self) -> &str {
        &self.wkt
    }

    /// Returns the database-local source SRID preserved from EWKB or PostGIS.
    #[must_use]
    pub const fn source_srid(&self) -> Option<u32> {
        self.source_srid
    }

    /// Returns the optional CRS authority name and code.
    #[must_use]
    pub const fn authority(&self) -> Option<&Authority> {
        self.authority.as_ref()
    }

    /// Validates internal CRS provenance consistency.
    ///
    /// # Errors
    ///
    /// Returns an error when identifiers are zero, contradictory, or incomplete.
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

    /// Decodes a [`SpatialReference`] from its optional protobuf representation.
    ///
    /// # Errors
    ///
    /// Returns an error if authority fields are incomplete or validation fails.
    pub fn from_proto(value: Option<&proto::Crs>) -> Result<Self> {
        let Some(v) = value else {
            return Ok(Self::default());
        };
        ensure!(
            v.authority.is_empty() == v.authority_code.is_empty(),
            "incomplete CRS authority"
        );
        Self::new(
            (v.epsg != 0).then_some(v.epsg),
            v.wkt.clone(),
            v.source_srid,
            (!v.authority.is_empty()).then(|| Authority {
                name: v.authority.clone(),
                code: v.authority_code.clone(),
            }),
        )
    }

    /// Encodes this reference as an optional protobuf message.
    ///
    /// # Errors
    ///
    /// Returns an error if validation fails.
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

    /// Returns the SRID to emit in EWKB, preferring `source_srid` over `epsg`.
    #[must_use]
    pub const fn ewkb_srid(&self) -> Option<u32> {
        match self.source_srid {
            Some(srid) => Some(srid),
            None => self.epsg,
        }
    }
}

impl Dataset {
    /// Returns the dataset CRS provenance. `Dataset.srid` stores an explicit EPSG code.
    #[must_use]
    pub fn reference(&self) -> SpatialReference {
        SpatialReference {
            epsg: self.srid,
            wkt: self.wkt.clone(),
            source_srid: self.source_srid,
            authority: self.authority.clone(),
        }
    }

    /// Replaces the dataset CRS fields after validating `reference`.
    ///
    /// # Errors
    ///
    /// Returns an error if `reference` fails validation.
    pub fn set_reference(&mut self, reference: SpatialReference) -> Result<()> {
        reference.validate()?;
        self.srid = reference.epsg;
        self.wkt = reference.wkt;
        self.source_srid = reference.source_srid;
        self.authority = reference.authority;
        Ok(())
    }

    /// Materializes inferred layer definitions once while preserving explicit definitions.
    ///
    /// # Errors
    ///
    /// Returns an error if schema inference fails or exceeds `limits`.
    pub fn resolve_schemas(&mut self, limits: &Limits) -> Result<()> {
        self.schemas = crate::columns::schemas(self, limits)?
            .iter()
            .map(|s| Ok((s.name.clone(), LayerDefinition::try_from(s)?)))
            .collect::<Result<_>>()?;
        Ok(())
    }
}
