use crate::{
    LayerDefinition, Result,
    error::{ResultExt, bail, ensure},
    model::{Dataset, Feature, FeatureId, GeometryKind, IdKind, Limits, Properties},
    proto,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Default, Debug, Clone)]
pub struct TypeAccumulator {
    category: u8,
    negative: bool,
    large_unsigned: bool,
    float: bool,
    large_integer: bool,
}
impl TypeAccumulator {
    pub fn observe(&mut self, value: &Value) -> Result<()> {
        let category = match value {
            Value::Null => return Ok(()),
            Value::Bool(_) => 1,
            Value::Number(_) => 2,
            Value::String(_) => 3,
            _ => bail!("nested JSON/array properties are not supported"),
        };
        ensure!(
            self.category == 0 || self.category == category,
            "mixed property types; normalize the column explicitly"
        );
        self.category = category;
        if let Value::Number(n) = value {
            if let Some(i) = n.as_i64() {
                self.negative |= i < 0;
                self.large_integer |= i.unsigned_abs() > (1u64 << 53);
            } else if let Some(i) = n.as_u64() {
                self.large_unsigned |= i > i64::MAX as u64;
                self.large_integer |= i > (1u64 << 53);
            } else {
                ensure!(
                    n.to_string().contains(['.', 'e', 'E']),
                    "integer property exceeds 64-bit range"
                );
                ensure!(
                    n.as_f64().is_some_and(f64::is_finite),
                    "non-finite property number"
                );
                crate::numbers::float64(value)?;
                self.float = true;
            }
        }
        ensure!(
            !(self.negative && self.large_unsigned),
            "column mixes negative integers with uint64 values above int64::MAX"
        );
        ensure!(
            !(self.float && self.large_integer),
            "float promotion would lose integer precision above 2^53"
        );
        Ok(())
    }
    pub fn finish(&self) -> i32 {
        match self.category {
            1 => 1,
            2 if self.float => 7,
            2 if self.large_unsigned => 5,
            2 => 4,
            _ => 8,
        }
    }
}

#[derive(Debug)]
pub(crate) struct LayerAccumulator {
    pub name: String,
    pub geometry_type: GeometryKind,
    pub count: u64,
    properties: BTreeMap<String, TypeAccumulator>,
    ids: TypeAccumulator,
    has_ids: bool,
    pub declared: Option<LayerDefinition>,
}
impl LayerAccumulator {
    pub fn new(name: String, geometry_type: GeometryKind) -> Self {
        Self {
            name,
            geometry_type,
            count: 0,
            properties: BTreeMap::new(),
            ids: TypeAccumulator::default(),
            has_ids: false,
            declared: None,
        }
    }
    pub fn observe(&mut self, f: &Feature, limits: &Limits) -> Result<()> {
        if let Some(g) = &f.geometry {
            ensure!(
                g.kind() == self.geometry_type,
                "geometry type differs from layer schema"
            );
        }
        if let Some(s) = &self.declared {
            ensure!(
                f.properties
                    .keys()
                    .all(|k| s.properties.iter().any(|p| &p.name == k)),
                "undeclared property in source stream"
            );
        }
        for (k, v) in &f.properties {
            self.properties
                .entry(k.clone())
                .or_default()
                .observe(v)
                .with_context(|| format!("property {k}"))?;
        }
        ensure!(
            self.properties.len() <= limits.max_properties,
            "property schema limit exceeded"
        );
        if let Some(id) = &f.id {
            self.has_ids = true;
            self.ids.observe(&serde_json::to_value(id)?)?;
        }
        self.count = self
            .count
            .checked_add(1)
            .context("feature count overflow")?;
        Ok(())
    }
    pub fn finish(&self, id: u32) -> proto::LayerSchema {
        if let Some(s) = &self.declared {
            return proto::LayerSchema {
                id,
                name: self.name.clone(),
                geometry_type: self.geometry_type.as_i32(),
                feature_count: self.count,
                id_type: s.id_type.as_i32(),
                properties: s.properties.clone(),
            };
        }
        proto::LayerSchema {
            id,
            name: self.name.clone(),
            geometry_type: self.geometry_type.as_i32(),
            feature_count: self.count,
            id_type: if !self.has_ids {
                IdKind::Implicit.as_i32()
            } else {
                match self.ids.finish() {
                    8 => IdKind::String.as_i32(),
                    5 => IdKind::Uint64.as_i32(),
                    _ => IdKind::Int64.as_i32(),
                }
            },
            properties: self
                .properties
                .iter()
                .map(|(name, t)| proto::PropertySchema {
                    name: name.clone(),
                    r#type: t.finish(),
                })
                .collect(),
        }
    }
}

pub fn schemas(dataset: &Dataset, limits: &Limits) -> Result<Vec<proto::LayerSchema>> {
    dataset
        .layers
        .iter()
        .enumerate()
        .map(|(id, l)| {
            if let Some(s) = dataset.schemas.get(&l.name) {
                return Ok(proto::LayerSchema {
                    id: id.try_into()?,
                    name: l.name.clone(),
                    geometry_type: l.geometry_type.as_i32(),
                    feature_count: l.features.len() as u64,
                    id_type: s.id_type.as_i32(),
                    properties: s.properties.clone(),
                });
            }
            let mut a = LayerAccumulator::new(l.name.clone(), l.geometry_type);
            for f in &l.features {
                a.observe(f, limits)?;
            }
            Ok(a.finish(id.try_into()?))
        })
        .collect()
}

#[derive(Debug)]
pub(crate) struct Dictionary {
    values: Vec<String>,
    indexes: HashMap<String, u32>,
    max_strings: usize,
    bytes: usize,
    max_bytes: usize,
}
impl Dictionary {
    pub fn new(limits: &Limits) -> Self {
        Self {
            values: vec![String::new()],
            indexes: HashMap::from([(String::new(), 0)]),
            max_strings: limits.max_strings,
            bytes: 0,
            max_bytes: limits.max_proto_bytes,
        }
    }
    pub fn intern(&mut self, s: &str) -> Result<u32> {
        if let Some(id) = self.indexes.get(s) {
            return Ok(*id);
        }
        crate::budget::require(
            self.values.len() < self.max_strings,
            "string dictionary entry limit exceeded",
        )?;
        self.bytes = self
            .bytes
            .checked_add(s.len())
            .context("dictionary size overflow")?;
        crate::budget::require(
            self.bytes <= self.max_bytes,
            "string dictionary byte limit exceeded",
        )?;
        let id: u32 = self.values.len().try_into()?;
        self.values.push(s.to_string());
        self.indexes.insert(s.to_string(), id);
        Ok(id)
    }
    pub fn finish(self) -> proto::StringTable {
        proto::StringTable {
            values: self.values,
        }
    }
}

pub fn bitmap(values: &[bool]) -> Vec<u8> {
    if values.iter().all(|v| *v) {
        return vec![];
    }
    let mut b = vec![0; values.len().div_ceil(8)];
    for (i, v) in values.iter().enumerate() {
        if *v {
            b[i / 8] |= 1 << (i % 8);
        }
    }
    b
}
pub fn bit(b: &[u8], i: usize) -> bool {
    b.is_empty() || b[i / 8] & (1 << (i % 8)) != 0
}
pub fn validate_bitmap(b: &[u8], n: usize) -> Result<()> {
    ensure!(
        b.is_empty() || b.len() == n.div_ceil(8),
        "bitmap length mismatch"
    );
    if !b.is_empty() && !n.is_multiple_of(8) {
        ensure!(b[b.len() - 1] >> (n % 8) == 0, "nonzero bitmap padding");
    }
    Ok(())
}
fn dictionary_value(strings: &proto::StringTable, id: u32) -> Result<&str> {
    strings
        .values
        .get(id as usize)
        .map(String::as_str)
        .context("string dictionary index out of range")
}

pub fn encode_properties(
    features: &[Feature],
    schema: &proto::LayerSchema,
    dict: &mut Dictionary,
) -> Result<Vec<proto::PropertyColumn>> {
    schema
        .properties
        .iter()
        .map(|s| {
            let mut c = proto::PropertyColumn {
                name: dict.intern(&s.name)?,
                r#type: s.r#type,
                ..Default::default()
            };
            let mut valid = Vec::with_capacity(features.len());
            let mut present = Vec::with_capacity(features.len());
            for f in features {
                let v = f.properties.get(&s.name);
                present.push(v.is_some());
                valid.push(v.is_some_and(|v| !v.is_null()));
                let v = v.filter(|v| !v.is_null());
                match s.r#type {
                    1 => c.bool_values.push(
                        v.map(|v| v.as_bool().context("expected bool"))
                            .transpose()?
                            .unwrap_or(false),
                    ),
                    2 => c.int32_values.push(
                        v.map(|v| {
                            Ok::<_, crate::Error>(i32::try_from(
                                v.as_i64().context("expected int32")?,
                            )?)
                        })
                        .transpose()?
                        .unwrap_or(0),
                    ),
                    3 => c.uint32_values.push(
                        v.map(|v| {
                            Ok::<_, crate::Error>(u32::try_from(
                                v.as_u64().context("expected uint32")?,
                            )?)
                        })
                        .transpose()?
                        .unwrap_or(0),
                    ),
                    4 => c.int64_values.push(
                        v.map(|v| v.as_i64().context("expected int64"))
                            .transpose()?
                            .unwrap_or(0),
                    ),
                    5 => c.uint64_values.push(
                        v.map(|v| v.as_u64().context("expected uint64"))
                            .transpose()?
                            .unwrap_or(0),
                    ),
                    6 => c
                        .float32_values
                        .push(v.map(crate::numbers::float32).transpose()?.unwrap_or(0.0)),
                    7 => c
                        .float64_values
                        .push(v.map(crate::numbers::float64).transpose()?.unwrap_or(0.0)),
                    8 => c.string_values.push(if let Some(v) = v {
                        dict.intern(v.as_str().context("expected string")?)?
                    } else {
                        0
                    }),
                    9 => c.timestamp_millis_values.push(
                        v.map(|v| v.as_i64().context("expected timestamp integer"))
                            .transpose()?
                            .unwrap_or(0),
                    ),
                    _ => bail!("unknown property type"),
                }
            }
            c.validity = bitmap(&valid);
            c.presence = bitmap(&present);
            Ok(c)
        })
        .collect()
}

pub fn decode_properties(
    columns: &[proto::PropertyColumn],
    schema: &proto::LayerSchema,
    strings: &proto::StringTable,
    n: usize,
) -> Result<Vec<Properties>> {
    ensure!(
        columns.len() == schema.properties.len(),
        "property column/schema count mismatch"
    );
    let mut rows = vec![BTreeMap::new(); n];
    for (c, s) in columns.iter().zip(&schema.properties) {
        ensure!(
            dictionary_value(strings, c.name)? == s.name && c.r#type == s.r#type,
            "property column/schema mismatch"
        );
        validate_bitmap(&c.validity, n)?;
        validate_bitmap(&c.presence, n)?;
        let lengths = [
            c.bool_values.len(),
            c.int32_values.len(),
            c.uint32_values.len(),
            c.int64_values.len(),
            c.uint64_values.len(),
            c.float32_values.len(),
            c.float64_values.len(),
            c.string_values.len(),
            c.timestamp_millis_values.len(),
        ];
        ensure!((1..=9).contains(&c.r#type), "unknown property type");
        for (i, len) in lengths.iter().enumerate() {
            ensure!(
                *len == if i + 1 == c.r#type as usize { n } else { 0 },
                "property value buffer length/type mismatch"
            );
        }
        for (i, row) in rows.iter_mut().enumerate() {
            let valid = bit(&c.validity, i);
            let present = bit(&c.presence, i);
            ensure!(
                present || !valid,
                "absent property cannot have a valid value"
            );
            if !present {
                continue;
            }
            let value = if !valid {
                Value::Null
            } else {
                match c.r#type {
                    1 => Value::Bool(c.bool_values[i]),
                    2 => Value::from(c.int32_values[i]),
                    3 => Value::from(c.uint32_values[i]),
                    4 => Value::from(c.int64_values[i]),
                    5 => Value::from(c.uint64_values[i]),
                    6 => {
                        ensure!(
                            c.float32_values[i].is_finite(),
                            "non-finite float32 property"
                        );
                        Value::from(c.float32_values[i])
                    }
                    7 => {
                        ensure!(
                            c.float64_values[i].is_finite(),
                            "non-finite float64 property"
                        );
                        Value::from(c.float64_values[i])
                    }
                    8 => Value::from(dictionary_value(strings, c.string_values[i])?),
                    9 => Value::from(c.timestamp_millis_values[i]),
                    _ => unreachable!(),
                }
            };
            row.insert(s.name.clone(), value);
        }
    }
    Ok(rows)
}

pub fn encode_ids(
    features: &[Feature],
    kind: i32,
    dict: &mut Dictionary,
) -> Result<proto::IdColumn> {
    let mut out = proto::IdColumn {
        r#type: kind,
        ..Default::default()
    };
    if kind == 0 {
        ensure!(
            features.iter().all(|f| f.id.is_none()),
            "unexpected external ID in implicit-ID layer"
        );
        return Ok(out);
    }
    let mut valid = Vec::new();
    for f in features {
        valid.push(f.id.is_some());
        let v = f.id.as_ref().map(serde_json::to_value).transpose()?;
        match kind {
            1 => out.uint64_values.push(
                v.as_ref()
                    .map(|v| v.as_u64().context("expected unsigned feature ID"))
                    .transpose()?
                    .unwrap_or(0),
            ),
            2 => out.string_values.push(if let Some(v) = &v {
                dict.intern(v.as_str().context("expected string ID")?)?
            } else {
                0
            }),
            3 => out.int64_values.push(
                v.as_ref()
                    .map(|v| v.as_i64().context("expected signed feature ID"))
                    .transpose()?
                    .unwrap_or(0),
            ),
            _ => bail!("unknown ID type"),
        }
    }
    out.validity = bitmap(&valid);
    Ok(out)
}

pub fn decode_ids(
    c: &proto::IdColumn,
    kind: i32,
    n: usize,
    strings: &proto::StringTable,
) -> Result<Vec<Option<FeatureId>>> {
    ensure!(
        c.r#type == kind && (0..=3).contains(&kind),
        "ID column/schema mismatch"
    );
    validate_bitmap(&c.validity, n)?;
    ensure!(
        c.uint64_values.len() == if kind == 1 { n } else { 0 },
        "ID uint64 buffer length mismatch"
    );
    ensure!(
        c.string_values.len() == if kind == 2 { n } else { 0 },
        "ID string buffer length mismatch"
    );
    ensure!(
        c.int64_values.len() == if kind == 3 { n } else { 0 },
        "ID int64 buffer length mismatch"
    );
    if kind == 0 {
        ensure!(
            c.validity.is_empty(),
            "implicit IDs must not have validity data"
        );
    }
    (0..n)
        .map(|i| {
            Ok(if kind == 0 || !bit(&c.validity, i) {
                None
            } else {
                Some(match kind {
                    1 => FeatureId::Unsigned(c.uint64_values[i]),
                    2 => {
                        FeatureId::String(dictionary_value(strings, c.string_values[i])?.to_owned())
                    }
                    3 => {
                        if c.int64_values[i] >= 0 {
                            FeatureId::Unsigned(c.int64_values[i] as u64)
                        } else {
                            FeatureId::Signed(c.int64_values[i])
                        }
                    }
                    _ => unreachable!(),
                })
            })
        })
        .collect()
}
