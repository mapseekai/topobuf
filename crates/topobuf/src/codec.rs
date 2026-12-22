//! Chunk-level encoding, validation, and decoding between in-memory datasets and protobuf.

use crate::{
    EncodeOptions, Result, SpatialReference, columns,
    coordinates::{self, Float64Codec},
    error::{ResultExt, bail, ensure},
    model::{
        BitCoord, Dataset, Dimensions, Feature, Geometry, GeometryKind, IdKind, Limits,
        validate_geometry,
    },
    proto,
};
use std::collections::BTreeSet;

/// Borrowed slice of consecutive features belonging to a single layer inside a chunk.
#[derive(Debug)]
pub struct ChunkInput<'a> {
    /// Target layer schema index.
    pub layer_id: u32,
    /// Starting row index within the layer.
    pub row_start: u64,
    /// Ordered features encoded into this chunk.
    pub features: &'a [Feature],
}

/// Decoded features belonging to one layer within a chunk.
#[derive(Debug)]
pub struct DecodedLayer {
    /// Layer schema index.
    pub layer_id: u32,
    /// Starting row index within the layer.
    pub row_start: u64,
    /// Decoded feature rows in order.
    pub features: Vec<Feature>,
}

/// Validated, decoded chunk contents returned by [`decode_chunk`] and `Reader::read_chunk`.
#[derive(Debug)]
pub struct DecodedChunk {
    /// Sequential chunk identifier.
    pub id: u32,
    /// Decoded layers contained in this chunk.
    pub layers: Vec<DecodedLayer>,
    /// Number of unique shared arcs stored in the chunk.
    pub arc_count: usize,
    /// Total number of stored coordinate positions across arcs and point buffers.
    pub stored_coordinates: usize,
    /// Optional chunk bounding box.
    pub bbox: Option<proto::BoundingBox>,
}

/// Builds and validates [`proto::DatasetMetadata`] from an in-memory [`Dataset`].
///
/// # Errors
///
/// Returns an error if `dataset` fails validation, schema inference, or CRS encoding.
pub fn metadata(dataset: &Dataset, options: &EncodeOptions) -> Result<proto::DatasetMetadata> {
    dataset.validate(&options.limits)?;
    let coordinate_codec = Float64Codec::new(dataset.dimensions);
    let mut bbox = None;
    if let Some(bounds) = dataset.bounds() {
        for p in bounds {
            coordinates::extend_bounds(
                &mut bbox,
                &coordinate_codec.encode(&p)?,
                dataset.dimensions,
            );
        }
    }
    let m = proto::DatasetMetadata {
        name: dataset.name.clone(),
        dimensions: dataset.dimensions.as_u32(),
        coordinate_encoding: proto::CoordinateEncoding::Float64Bits as i32,
        crs: dataset.reference().to_proto()?,
        metadata: dataset.metadata.clone(),
        bbox,
        layers: columns::schemas(dataset, &options.limits)?,
    };
    validate_metadata(&m, &options.limits)?;
    Ok(m)
}

/// Validates dataset-level protobuf metadata against TopoBuf 0.2 rules and `limits`.
///
/// # Errors
///
/// Returns an error if dimensions, encoding, CRS, bounding box, or layer schemas are invalid.
pub fn validate_metadata(m: &proto::DatasetMetadata, limits: &Limits) -> Result<()> {
    let dimensions = Dimensions::try_from(m.dimensions)?;
    ensure!(
        m.coordinate_encoding == proto::CoordinateEncoding::Float64Bits as i32,
        "TopoBuf 0.2 requires FLOAT64_BITS coordinate encoding"
    );
    ensure!(
        m.layers.len() <= limits.max_layers,
        "layer schema limit exceeded"
    );
    if let Some(b) = &m.bbox {
        coordinates::validate_bounds(b, dimensions)?;
    }
    SpatialReference::from_proto(m.crs.as_ref())?;
    let mut names = BTreeSet::new();
    for (id, s) in m.layers.iter().enumerate() {
        ensure!(
            s.id as usize == id,
            "layer IDs must be consecutive schema indexes"
        );
        GeometryKind::try_from(s.geometry_type)?;
        ensure!(names.insert(&s.name), "duplicate layer schema name");
        IdKind::try_from(s.id_type)?;
        ensure!(
            s.properties.len() <= limits.max_properties,
            "property schema limit exceeded"
        );
        let mut props = BTreeSet::new();
        for p in &s.properties {
            ensure!(
                (1..=9).contains(&p.r#type) && props.insert(&p.name),
                "invalid/duplicate property schema"
            );
        }
    }
    Ok(())
}

fn push_offset(out: &mut Vec<u32>, length: usize) -> Result<()> {
    out.push(length.try_into().context("offset exceeds uint32")?);
    Ok(())
}
fn geometry_buffer(
    kind: GeometryKind,
    geometries: &[Option<Geometry<BitCoord>>],
    arcs: &mut crate::topology::ArcBuilder,
    d: Dimensions,
) -> Result<proto::layer::Geometry> {
    let mut go = vec![0];
    let mut po = vec![0];
    let mut ro = vec![0];
    let mut refs = vec![];
    let mut coordinates = vec![];
    let dims = d.as_usize();
    for g in geometries {
        if let Some(g) = g {
            ensure!(g.kind() == kind, "geometry kind mismatch");
            match g {
                Geometry::Point(p) => {
                    if let Some(p) = p {
                        coordinates.extend_from_slice(&p[..dims]);
                    }
                }
                Geometry::MultiPoint(p) => {
                    for p in p {
                        coordinates.extend_from_slice(&p[..dims]);
                    }
                }
                Geometry::LineString(p) => refs.extend(arcs.references(p)?),
                Geometry::MultiLineString(p) => {
                    for p in p {
                        refs.extend(arcs.references(p)?);
                        push_offset(&mut po, refs.len())?;
                    }
                }
                Geometry::Polygon(p) => {
                    for p in p {
                        refs.extend(arcs.references(p)?);
                        push_offset(&mut ro, refs.len())?;
                    }
                }
                Geometry::MultiPolygon(p) => {
                    for p in p {
                        for p in p {
                            refs.extend(arcs.references(p)?);
                            push_offset(&mut ro, refs.len())?;
                        }
                        push_offset(&mut po, ro.len() - 1)?;
                    }
                }
            }
        }
        let end = match kind {
            GeometryKind::Point | GeometryKind::MultiPoint => coordinates.len() / dims,
            GeometryKind::LineString => refs.len(),
            GeometryKind::MultiLineString | GeometryKind::MultiPolygon => po.len() - 1,
            GeometryKind::Polygon => ro.len() - 1,
        };
        push_offset(&mut go, end)?;
    }
    use proto::layer::Geometry as G;
    Ok(match kind {
        GeometryKind::Point => G::Points(proto::PointGeometry {
            geometry_offsets: go,
            coordinates,
        }),
        GeometryKind::MultiPoint => G::Multipoints(proto::MultiPointGeometry {
            geometry_offsets: go,
            coordinates,
        }),
        GeometryKind::LineString => G::Lines(proto::LineGeometry {
            geometry_offsets: go,
            arc_refs: refs,
        }),
        GeometryKind::MultiLineString => G::Multilines(proto::MultiLineGeometry {
            geometry_offsets: go,
            part_offsets: po,
            arc_refs: refs,
        }),
        GeometryKind::Polygon => G::Polygons(proto::PolygonGeometry {
            geometry_offsets: go,
            ring_offsets: ro,
            arc_refs: refs,
        }),
        GeometryKind::MultiPolygon => G::Multipolygons(proto::MultiPolygonGeometry {
            geometry_offsets: go,
            polygon_offsets: po,
            ring_offsets: ro,
            arc_refs: refs,
        }),
    })
}

/// Encodes one chunk of layer slices into a validated protobuf [`proto::Chunk`].
///
/// # Errors
///
/// Returns an error if metadata, row bounds, properties, geometries, or budgets are invalid.
pub fn encode_chunk(
    id: u32,
    inputs: &[ChunkInput<'_>],
    m: &proto::DatasetMetadata,
    limits: &Limits,
) -> Result<proto::Chunk> {
    validate_metadata(m, limits)?;
    let dimensions = Dimensions::try_from(m.dimensions)?;
    let coordinate_codec = Float64Codec::new(dimensions);
    let mut encoded_geometries = Vec::new();
    let mut ids = BTreeSet::new();
    let mut n = 0usize;
    let mut input_coordinates = 0usize;
    for input in inputs {
        ensure!(ids.insert(input.layer_id), "duplicate chunk layer");
        let schema = m
            .layers
            .get(input.layer_id as usize)
            .context("invalid layer ID")?;
        let end = input
            .row_start
            .checked_add(input.features.len() as u64)
            .context("row index overflow")?;
        ensure!(
            end <= schema.feature_count,
            "chunk rows exceed layer schema count"
        );
        n = n
            .checked_add(input.features.len())
            .context("feature count overflow")?;
        crate::budget::require(n <= limits.max_features, "chunk feature limit exceeded")?;
        let property_names: BTreeSet<_> =
            schema.properties.iter().map(|p| p.name.as_str()).collect();
        for f in input.features {
            ensure!(
                f.properties
                    .keys()
                    .all(|k| property_names.contains(k.as_str())),
                "feature contains an undeclared property"
            );
            if let Some(g) = &f.geometry {
                input_coordinates = input_coordinates
                    .checked_add(g.coordinate_count())
                    .context("coordinate count overflow")?;
                crate::budget::require(
                    input_coordinates <= limits.max_coordinates,
                    "chunk input coordinate budget exceeded",
                )?;
                validate_geometry(g, dimensions, limits)?;
            }
        }
        encoded_geometries.push(
            input
                .features
                .iter()
                .map(|f| {
                    f.geometry
                        .as_ref()
                        .map(|g| coordinate_codec.geometry(g))
                        .transpose()
                })
                .collect::<Result<Vec<_>>>()?,
        );
    }
    let mut arcs = crate::topology::ArcBuilder::new(
        encoded_geometries
            .iter()
            .flatten()
            .filter_map(Option::as_ref),
        limits,
    )?;
    let mut dict = columns::Dictionary::new(limits);
    let mut chunk = proto::Chunk {
        id,
        ..Default::default()
    };
    for (input, gs) in inputs.iter().zip(&encoded_geometries) {
        let s = &m.layers[input.layer_id as usize];
        let kind = GeometryKind::try_from(s.geometry_type)?;
        let mut bbox = None;
        for g in gs.iter().flatten() {
            g.visit(&mut |p| coordinates::extend_bounds(&mut bbox, p, dimensions));
        }
        coordinates::union_bounds(&mut chunk.bbox, bbox.as_ref());
        chunk.layers.push(proto::Layer {
            name: dict.intern(&s.name)?,
            geometry_type: s.geometry_type,
            feature_count: input.features.len().try_into()?,
            ids: Some(columns::encode_ids(input.features, s.id_type, &mut dict)?),
            geometry: Some(geometry_buffer(kind, gs, &mut arcs, dimensions)?),
            properties: columns::encode_properties(input.features, s, &mut dict)?,
            bbox,
            layer_id: input.layer_id,
            row_start: input.row_start,
            geometry_validity: columns::bitmap(&gs.iter().map(Option::is_some).collect::<Vec<_>>()),
        });
    }
    chunk.arcs = Some(arcs.finish(dimensions)?);
    chunk.strings = Some(dict.finish());
    ensure!(
        coordinates::contains(m.bbox.as_ref(), chunk.bbox.as_ref()),
        "encoded chunk exceeds dataset bbox"
    );
    Ok(chunk)
}

/// Validates that an offset table starts at `0`, ends at `target`, and is nondecreasing.
///
/// # Errors
///
/// Returns an error if the length, endpoints, or monotonicity checks fail.
pub fn validate_offsets(offsets: &[u32], count: usize, target: usize) -> Result<()> {
    ensure!(
        offsets.len() == count.checked_add(1).context("offset length overflow")?,
        "offset count mismatch"
    );
    ensure!(
        offsets.first() == Some(&0),
        "offset buffer must start at zero"
    );
    ensure!(
        offsets.last().copied().map(|v| v as usize) == Some(target),
        "offset buffer terminal mismatch"
    );
    ensure!(
        offsets.windows(2).all(|v| v[0] <= v[1]),
        "offsets must be nondecreasing"
    );
    Ok(())
}
fn interval(offsets: &[u32], i: usize) -> std::ops::Range<usize> {
    offsets[i] as usize..offsets[i + 1] as usize
}

struct GeometryDecoder<'a> {
    arcs: &'a [Vec<BitCoord>],
    coordinate_codec: &'a Float64Codec,
    expanded: usize,
    limits: &'a Limits,
    estimated_base: usize,
}
impl GeometryDecoder<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.expanded = self
            .expanded
            .checked_add(n)
            .context("expanded coordinate count overflow")?;
        crate::budget::require(
            self.expanded <= self.limits.max_expanded_coordinates,
            "expanded geometry budget exceeded",
        )?;
        let memory = self
            .expanded
            .checked_mul(48)
            .and_then(|n| n.checked_add(self.estimated_base))
            .context("decoded memory size overflow")?;
        crate::budget::require(
            memory <= self.limits.max_decoded_bytes,
            "decoded geometry memory budget exceeded",
        )?;
        Ok(())
    }
    fn path(&mut self, refs: &[u32], ring: bool) -> Result<Vec<BitCoord>> {
        let mut out = Vec::new();
        for (i, r) in refs.iter().enumerate() {
            let arc = self
                .arcs
                .get((*r >> 1) as usize)
                .context("arc reference out of range")?;
            let reverse = *r & 1 != 0;
            let first = if reverse { arc.last() } else { arc.first() };
            if i != 0 {
                ensure!(
                    out.last() == first,
                    "disconnected arcs; implicit bridging is forbidden"
                );
            }
            let add = arc.len() - usize::from(i != 0);
            self.charge(add)?;
            out.try_reserve_exact(add)?;
            for j in usize::from(i != 0)..arc.len() {
                out.push(arc[if reverse { arc.len() - 1 - j } else { j }]);
            }
        }
        if ring {
            let (Some(first), Some(last)) = (out.first(), out.last()) else {
                bail!("ring is too short or not closed");
            };
            ensure!(
                out.len() >= 4
                    && coordinates::same_position(first, last, self.coordinate_codec.dimensions()),
                "ring is too short or not closed"
            );
        } else {
            ensure!(out.is_empty() || out.len() >= 2, "line is too short");
        }
        Ok(out)
    }
    fn points(&mut self, coords: &[u64], range: std::ops::Range<usize>) -> Result<Vec<BitCoord>> {
        self.charge(range.len())?;
        let d = self.coordinate_codec.dimensions().as_usize();
        let mut out = Vec::with_capacity(range.len());
        for i in range {
            let mut p = [0; 3];
            p[..d].copy_from_slice(&coords[i * d..(i + 1) * d]);
            out.push(p);
        }
        Ok(out)
    }
    fn layer(&mut self, layer: &proto::Layer) -> Result<Vec<Option<Geometry<BitCoord>>>> {
        use proto::layer::Geometry as G;
        let n = layer.feature_count as usize;
        let geom = layer
            .geometry
            .as_ref()
            .context("missing geometry buffers")?;
        columns::validate_bitmap(&layer.geometry_validity, n)?;
        let d = self.coordinate_codec.dimensions().as_usize();
        let (go, kind) = match geom {
            G::Points(g) => {
                ensure!(g.coordinates.len() % d == 0, "misaligned point buffer");
                validate_offsets(&g.geometry_offsets, n, g.coordinates.len() / d)?;
                ensure!(
                    g.geometry_offsets.windows(2).all(|v| v[1] - v[0] <= 1),
                    "Point has multiple positions"
                );
                (&g.geometry_offsets, 1)
            }
            G::Multipoints(g) => {
                ensure!(g.coordinates.len() % d == 0, "misaligned multipoint buffer");
                validate_offsets(&g.geometry_offsets, n, g.coordinates.len() / d)?;
                (&g.geometry_offsets, 2)
            }
            G::Lines(g) => {
                validate_offsets(&g.geometry_offsets, n, g.arc_refs.len())?;
                (&g.geometry_offsets, 3)
            }
            G::Multilines(g) => {
                ensure!(!g.part_offsets.is_empty(), "missing part offset sentinel");
                validate_offsets(&g.part_offsets, g.part_offsets.len() - 1, g.arc_refs.len())?;
                validate_offsets(&g.geometry_offsets, n, g.part_offsets.len() - 1)?;
                (&g.geometry_offsets, 4)
            }
            G::Polygons(g) => {
                ensure!(!g.ring_offsets.is_empty(), "missing ring offset sentinel");
                validate_offsets(&g.ring_offsets, g.ring_offsets.len() - 1, g.arc_refs.len())?;
                validate_offsets(&g.geometry_offsets, n, g.ring_offsets.len() - 1)?;
                (&g.geometry_offsets, 5)
            }
            G::Multipolygons(g) => {
                ensure!(
                    !g.polygon_offsets.is_empty() && !g.ring_offsets.is_empty(),
                    "missing polygon/ring offset sentinel"
                );
                validate_offsets(&g.ring_offsets, g.ring_offsets.len() - 1, g.arc_refs.len())?;
                validate_offsets(
                    &g.polygon_offsets,
                    g.polygon_offsets.len() - 1,
                    g.ring_offsets.len() - 1,
                )?;
                validate_offsets(&g.geometry_offsets, n, g.polygon_offsets.len() - 1)?;
                (&g.geometry_offsets, 6)
            }
        };
        ensure!(kind == layer.geometry_type, "geometry type/oneof mismatch");
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            if !columns::bit(&layer.geometry_validity, i) {
                ensure!(go[i] == go[i + 1], "null geometry must have empty buffers");
                out.push(None);
                continue;
            }
            let value = match geom {
                G::Points(g) => Geometry::Point(
                    self.points(&g.coordinates, interval(go, i))?
                        .first()
                        .copied(),
                ),
                G::Multipoints(g) => {
                    Geometry::MultiPoint(self.points(&g.coordinates, interval(go, i))?)
                }
                G::Lines(g) => {
                    Geometry::LineString(self.path(&g.arc_refs[interval(go, i)], false)?)
                }
                G::Multilines(g) => {
                    let mut p = Vec::new();
                    for j in interval(go, i) {
                        p.push(self.path(&g.arc_refs[interval(&g.part_offsets, j)], false)?);
                    }
                    Geometry::MultiLineString(p)
                }
                G::Polygons(g) => {
                    let mut p = Vec::new();
                    for j in interval(go, i) {
                        p.push(self.path(&g.arc_refs[interval(&g.ring_offsets, j)], true)?);
                    }
                    Geometry::Polygon(p)
                }
                G::Multipolygons(g) => {
                    let mut p = Vec::new();
                    for j in interval(go, i) {
                        let mut rings = Vec::new();
                        for k in interval(&g.polygon_offsets, j) {
                            rings.push(self.path(&g.arc_refs[interval(&g.ring_offsets, k)], true)?);
                        }
                        p.push(rings);
                    }
                    Geometry::MultiPolygon(p)
                }
            };
            out.push(Some(value));
        }
        Ok(out)
    }
}

/// Structurally validates and decodes a protobuf [`proto::Chunk`] into features.
///
/// # Errors
///
/// Returns an error if metadata, offsets, arcs, properties, bounds, or budgets are invalid.
pub fn decode_chunk(
    chunk: &proto::Chunk,
    m: &proto::DatasetMetadata,
    limits: &Limits,
) -> Result<DecodedChunk> {
    validate_metadata(m, limits)?;
    let dimensions = Dimensions::try_from(m.dimensions)?;
    let dims = dimensions.as_usize();
    let coordinate_codec = Float64Codec::new(dimensions);
    let strings = chunk.strings.as_ref().context("missing string table")?;
    ensure!(
        strings.values.first().is_some_and(String::is_empty),
        "string table index zero must be empty string"
    );
    ensure!(
        strings.values.len() <= limits.max_strings,
        "string table count limit exceeded"
    );
    let table = chunk.arcs.as_ref().context("missing arc table")?;
    ensure!(!table.offsets.is_empty(), "missing arc offset sentinel");
    let arc_count = table.offsets.len() - 1;
    ensure!(arc_count <= limits.max_arcs, "arc count limit exceeded");
    validate_offsets(&table.offsets, arc_count, table.coordinates.len())?;
    crate::budget::require(
        table.coordinates.len() / dims <= limits.max_coordinates,
        "stored coordinate limit exceeded",
    )?;
    let mut stored_coordinates = table.coordinates.len() / dims;
    for layer in &chunk.layers {
        use proto::layer::Geometry as G;
        let scalars = match &layer.geometry {
            Some(G::Points(g)) => g.coordinates.len(),
            Some(G::Multipoints(g)) => g.coordinates.len(),
            _ => 0,
        };
        ensure!(scalars.is_multiple_of(dims), "misaligned point coordinates");
        stored_coordinates = stored_coordinates
            .checked_add(scalars / dims)
            .context("stored coordinate count overflow")?;
    }
    crate::budget::require(
        stored_coordinates <= limits.max_coordinates,
        "aggregate stored coordinate budget exceeded",
    )?;
    let estimated_base = estimate_decoded_base(chunk, m.dimensions, limits)?;
    let mut arcs = Vec::with_capacity(arc_count);
    for id in 0..arc_count {
        let arc = coordinates::decoded_arc(table, id, dimensions)?;
        ensure!(arc.len() >= 2, "arc must have at least two positions");
        for p in &arc {
            coordinate_codec.restore(p)?;
        }
        arcs.push(arc);
    }
    let mut gd = GeometryDecoder {
        arcs: &arcs,
        coordinate_codec: &coordinate_codec,
        expanded: 0,
        limits,
        estimated_base,
    };
    let mut result = DecodedChunk {
        id: chunk.id,
        layers: vec![],
        arc_count,
        stored_coordinates,
        bbox: chunk.bbox.clone(),
    };
    ensure!(
        chunk.layers.len() <= limits.max_layers,
        "chunk layer limit exceeded"
    );
    let mut ids = BTreeSet::new();
    let mut total_features = 0usize;
    let mut actual_chunk_bbox = None;
    for layer in &chunk.layers {
        ensure!(ids.insert(layer.layer_id), "duplicate layer in chunk");
        let schema = m
            .layers
            .get(layer.layer_id as usize)
            .context("invalid layer schema ID")?;
        ensure!(
            strings.values.get(layer.name as usize) == Some(&schema.name),
            "layer name/schema mismatch"
        );
        ensure!(
            layer.geometry_type == schema.geometry_type,
            "layer geometry/schema mismatch"
        );
        let n = layer.feature_count as usize;
        total_features = total_features
            .checked_add(n)
            .context("feature count overflow")?;
        crate::budget::require(
            total_features <= limits.max_features,
            "chunk feature count limit exceeded",
        )?;
        ensure!(
            layer
                .row_start
                .checked_add(n as u64)
                .is_some_and(|end| end <= schema.feature_count),
            "layer rows exceed schema count"
        );
        let row_memory = n
            .checked_mul(
                schema
                    .properties
                    .len()
                    .checked_mul(128)
                    .context("property budget overflow")?
                    .checked_add(256)
                    .context("property budget overflow")?,
            )
            .context("property budget overflow")?;
        crate::budget::require(
            row_memory <= limits.max_decoded_bytes,
            "decoded property row budget exceeded",
        )?;
        let ids = columns::decode_ids(
            layer.ids.as_ref().context("missing ID column")?,
            schema.id_type,
            n,
            strings,
        )?;
        let properties = columns::decode_properties(&layer.properties, schema, strings, n)?;
        let geometries = gd.layer(layer)?;
        let mut bbox = None;
        let mut features = Vec::with_capacity(n);
        for ((g, id), properties) in geometries.into_iter().zip(ids).zip(properties) {
            let geometry = if let Some(g) = g {
                g.visit(&mut |p| coordinates::extend_bounds(&mut bbox, p, dimensions));
                Some(g.try_map(&mut |p| coordinate_codec.restore(p))?)
            } else {
                None
            };
            if let Some(g) = &geometry {
                validate_geometry(g, dimensions, limits)?;
            }
            features.push(Feature {
                id,
                geometry,
                properties,
            });
        }
        if let Some(b) = &layer.bbox {
            coordinates::validate_bounds(b, dimensions)?;
        }
        ensure!(
            coordinates::contains(layer.bbox.as_ref(), bbox.as_ref()),
            "layer bbox does not contain geometry"
        );
        coordinates::union_bounds(&mut actual_chunk_bbox, bbox.as_ref());
        result.layers.push(DecodedLayer {
            layer_id: layer.layer_id,
            row_start: layer.row_start,
            features,
        });
    }
    if let Some(b) = &chunk.bbox {
        coordinates::validate_bounds(b, dimensions)?;
    }
    ensure!(
        coordinates::contains(chunk.bbox.as_ref(), actual_chunk_bbox.as_ref()),
        "chunk bbox does not contain layers"
    );
    ensure!(
        coordinates::contains(m.bbox.as_ref(), chunk.bbox.as_ref()),
        "chunk bbox exceeds dataset bbox"
    );
    Ok(result)
}

// Account for dictionary expansion BEFORE cloning values into per-feature maps.
fn estimate_decoded_base(chunk: &proto::Chunk, dimensions: u32, limits: &Limits) -> Result<usize> {
    let strings = &chunk
        .strings
        .as_ref()
        .context("missing string table")?
        .values;
    let mut bytes = 0usize;
    fn charge(total: &mut usize, n: usize, limits: &Limits) -> Result<()> {
        *total = total
            .checked_add(n)
            .context("decoded byte estimate overflow")?;
        crate::budget::require(
            *total <= limits.max_decoded_bytes,
            "decoded string/property memory budget exceeded",
        )?;
        Ok(())
    }
    for text in strings {
        charge(
            &mut bytes,
            text.len().checked_add(24).context("string size overflow")?,
            limits,
        )?;
    }
    if let Some(arcs) = &chunk.arcs {
        charge(
            &mut bytes,
            arcs.coordinates
                .len()
                .checked_mul(16)
                .context("arc size overflow")?,
            limits,
        )?;
        charge(
            &mut bytes,
            arcs.offsets
                .len()
                .checked_mul(24)
                .context("arc size overflow")?,
            limits,
        )?;
    }
    for layer in &chunk.layers {
        let n = layer.feature_count as usize;
        let row = layer
            .properties
            .len()
            .checked_mul(160)
            .and_then(|v| v.checked_add(256))
            .context("row size overflow")?;
        charge(
            &mut bytes,
            n.checked_mul(row).context("row size overflow")?,
            limits,
        )?;
        for column in &layer.properties {
            let name = strings
                .get(column.name as usize)
                .context("invalid column name index")?;
            charge(
                &mut bytes,
                n.checked_mul(name.len()).context("key size overflow")?,
                limits,
            )?;
            for &index in &column.string_values {
                charge(
                    &mut bytes,
                    strings
                        .get(index as usize)
                        .context("invalid string index")?
                        .len(),
                    limits,
                )?;
            }
        }
        if let Some(ids) = &layer.ids {
            for &index in &ids.string_values {
                charge(
                    &mut bytes,
                    strings
                        .get(index as usize)
                        .context("invalid ID string index")?
                        .len(),
                    limits,
                )?;
            }
        }
        use proto::layer::Geometry as G;
        let offsets = match layer.geometry.as_ref() {
            Some(G::Points(g)) => {
                g.geometry_offsets.len() + g.coordinates.len() / dimensions as usize
            }
            Some(G::Multipoints(g)) => {
                g.geometry_offsets.len() + g.coordinates.len() / dimensions as usize
            }
            Some(G::Lines(g)) => g.geometry_offsets.len(),
            Some(G::Multilines(g)) => g.geometry_offsets.len() + g.part_offsets.len(),
            Some(G::Polygons(g)) => g.geometry_offsets.len() + g.ring_offsets.len(),
            Some(G::Multipolygons(g)) => {
                g.geometry_offsets.len() + g.polygon_offsets.len() + g.ring_offsets.len()
            }
            None => 0,
        };
        charge(
            &mut bytes,
            offsets.checked_mul(32).context("part size overflow")?,
            limits,
        )?;
    }
    Ok(bytes)
}
