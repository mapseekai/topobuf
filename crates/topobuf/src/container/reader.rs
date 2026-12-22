//! Seekable TopoBuf container reader and structural validator.

use super::{
    FOOTER_SIZE, FRAME_SIZE, HEADER_SIZE, MAX_COMPRESSED_OVERHEAD,
    compression::{Compression, decompress},
    u32_at, u64_at,
};
use crate::{
    Error, LayerDefinition, Result, SpatialReference,
    codec::{self, DecodedChunk},
    coordinates,
    error::{ResultExt, bail, ensure},
    model::{Dataset, Dimensions, Feature, FeatureId, Geometry, GeometryKind, Layer, Limits},
    proto,
    wire::{self, MessageKind},
};
use prost::Message;
use std::{
    collections::BTreeSet,
    fmt,
    io::{Read, Seek, SeekFrom},
    sync::OnceLock,
};

/// Summary returned by [`Reader::validate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ValidationReport {
    /// Number of verified chunk frames.
    pub chunks: usize,
    /// Total feature count across all chunks.
    pub features: u64,
    /// Total unique arc count summed across all chunks.
    pub arcs: u64,
    /// Total stored coordinate count summed across all chunks.
    pub stored_coordinates: u64,
}

/// Seekable reader supporting indexed chunk decoding, bounding-box queries, and validation.
pub struct Reader<R> {
    source: R,
    metadata: proto::DatasetMetadata,
    index: proto::ChunkIndex,
    limits: Limits,
    file_len: u64,
    tree: OnceLock<crate::spatial::PackedTree>,
}

impl<R> fmt::Debug for Reader<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reader")
            .field("file_len", &self.file_len)
            .field("chunks", &self.index.entries.len())
            .field("layers", &self.metadata.layers.len())
            .finish_non_exhaustive()
    }
}

impl<R: Read + Seek> Reader<R> {
    /// Opens a TopoBuf container, verifying header, metadata, footer, and chunk index integrity.
    ///
    /// # Errors
    ///
    /// Returns an error if the container is truncated, corrupt, uses an unsupported version,
    /// or violates `limits`.
    pub fn open(mut source: R, limits: Limits) -> Result<Self> {
        let file_len = source.seek(SeekFrom::End(0))?;
        if file_len < HEADER_SIZE + FOOTER_SIZE {
            return Err(Error::format("truncated TopoBuf file"));
        }
        source.seek(SeekFrom::Start(0))?;
        let mut h = [0u8; 16];
        source.read_exact(&mut h)?;
        if &h[..4] != b"TOPB" {
            return Err(Error::format("invalid TOPB magic"));
        }
        if h[4] != 0 || h[5] != 2 {
            return Err(Error::format(format!(
                "unsupported TopoBuf version {}.{}; 0.2 requires lossless coordinates; re-export legacy 0.1 files from the original source",
                h[4], h[5]
            )));
        }
        if h[6..8] != 1u16.to_le_bytes() {
            return Err(Error::format("unsupported file flags"));
        }
        let metadata_len = u32_at(&h, 8)? as usize;
        crate::budget::require(
            metadata_len <= limits.max_proto_bytes,
            "metadata length exceeds budget",
        )?;
        let metadata_end = HEADER_SIZE + metadata_len as u64;
        if metadata_end > file_len - FOOTER_SIZE {
            return Err(Error::format("metadata exceeds file bounds"));
        }
        let mut bytes = vec![0; metadata_len];
        source.read_exact(&mut bytes)?;
        if crc32c::crc32c(&bytes) != u32_at(&h, 12)? {
            return Err(Error::format("metadata CRC32C mismatch"));
        }
        wire::preflight(&bytes, MessageKind::Metadata, &limits)?;
        let metadata = proto::DatasetMetadata::decode(bytes.as_slice())?;
        codec::validate_metadata(&metadata, &limits)?;
        let dimensions = Dimensions::try_from(metadata.dimensions)?;
        source.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;
        let mut f = [0u8; 24];
        source.read_exact(&mut f)?;
        if &f[..4] != b"TEND" {
            return Err(Error::format("invalid footer magic"));
        }
        let index_offset = u64_at(&f, 4)?;
        let index_length = u64_at(&f, 12)?;
        if index_offset < metadata_end
            || index_offset.checked_add(index_length) != Some(file_len - FOOTER_SIZE)
        {
            return Err(Error::format("invalid index range"));
        }
        crate::budget::require(
            index_length <= limits.max_proto_bytes as u64,
            "index length exceeds budget",
        )?;
        source.seek(SeekFrom::Start(index_offset))?;
        let mut bytes = vec![0; index_length as usize];
        source.read_exact(&mut bytes)?;
        if crc32c::crc32c(&bytes) != u32_at(&f, 20)? {
            return Err(Error::format("index CRC32C mismatch"));
        }
        wire::preflight(&bytes, MessageKind::Index, &limits)?;
        let index = proto::ChunkIndex::decode(bytes.as_slice())?;
        crate::budget::require(
            index.entries.len() <= limits.max_chunks,
            "chunk index count limit exceeded",
        )?;
        let mut cursor = metadata_end;
        let mut ids = BTreeSet::new();
        for entry in &index.entries {
            if !ids.insert(entry.chunk_id) {
                return Err(Error::format("duplicate chunk ID in index"));
            }
            if entry.offset != cursor || entry.length < FRAME_SIZE {
                return Err(Error::format(
                    "overlapping, gapped, or undersized chunk range",
                ));
            }
            cursor = cursor
                .checked_add(entry.length)
                .context("chunk offset overflow")?;
            if cursor > index_offset {
                return Err(Error::format("chunk overlaps index/footer"));
            }
            if let Some(b) = &entry.bbox {
                coordinates::validate_bounds(b, dimensions)?;
            }
            if !coordinates::contains(metadata.bbox.as_ref(), entry.bbox.as_ref()) {
                return Err(Error::format("index bbox exceeds dataset bbox"));
            }
        }
        if cursor != index_offset {
            return Err(Error::format("unindexed bytes before chunk index"));
        }
        Ok(Self {
            source,
            metadata,
            index,
            limits,
            file_len,
            tree: OnceLock::new(),
        })
    }

    /// Returns the verified dataset metadata.
    #[must_use]
    pub fn metadata(&self) -> &proto::DatasetMetadata {
        &self.metadata
    }

    /// Returns the verified chunk index.
    #[must_use]
    pub fn index(&self) -> &proto::ChunkIndex {
        &self.index
    }

    /// Returns the total byte length of the underlying file.
    #[must_use]
    pub fn file_len(&self) -> u64 {
        self.file_len
    }

    /// Returns the active resource limits.
    #[must_use]
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Reads, decompresses, and checksum-verifies one chunk protobuf payload.
    ///
    /// Call [`Self::read_chunk`] to also run structural geometry and column validation.
    ///
    /// # Errors
    ///
    /// Returns an error if `index` is out of range, frame framing or checksum fails,
    /// or the chunk exceeds resource limits.
    pub fn read_chunk_proto(&mut self, index: usize) -> Result<proto::Chunk> {
        let entry = self
            .index
            .entries
            .get(index)
            .context("chunk index out of range")?
            .clone();
        self.source.seek(SeekFrom::Start(entry.offset))?;
        let mut h = [0u8; 32];
        self.source.read_exact(&mut h)?;
        if &h[..4] != b"TCHK" {
            return Err(Error::format("invalid chunk frame magic"));
        }
        if h[5] != 1 || h[6..8] != [0, 0] || h[28..32] != [0, 0, 0, 0] {
            return Err(Error::format("unsupported chunk flags/reserved fields"));
        }
        let codec = Compression::try_from(h[4])?;
        let raw_len = u64_at(&h, 8)?;
        let compressed_len = u64_at(&h, 16)?;
        if compressed_len.checked_add(FRAME_SIZE) != Some(entry.length) {
            return Err(Error::format("frame/index length mismatch"));
        }
        crate::budget::require(
            raw_len <= self.limits.max_proto_bytes as u64,
            "uncompressed chunk exceeds budget",
        )?;
        crate::budget::require(
            compressed_len <= self.limits.max_proto_bytes as u64 * 2 + MAX_COMPRESSED_OVERHEAD,
            "compressed chunk exceeds budget",
        )?;
        let mut payload = vec![0; usize::try_from(compressed_len)?];
        self.source.read_exact(&mut payload)?;
        let raw = decompress(&payload, codec, raw_len as usize, &self.limits)?;
        if crc32c::crc32c(&raw) != u32_at(&h, 24)? {
            return Err(Error::format("chunk CRC32C mismatch"));
        }
        wire::preflight(&raw, MessageKind::Chunk, &self.limits)?;
        let chunk = proto::Chunk::decode(raw.as_slice())?;
        if chunk.id != entry.chunk_id || chunk.bbox != entry.bbox {
            return Err(Error::format("chunk/index ID or bbox mismatch"));
        }
        let n = chunk.layers.iter().try_fold(0u64, |n, l| {
            n.checked_add(u64::from(l.feature_count))
                .context("chunk count overflow")
        })?;
        if n != u64::from(entry.feature_count) {
            return Err(Error::format("chunk/index feature count mismatch"));
        }
        Ok(chunk)
    }

    /// Reads and structurally validates a single chunk, decoding all its layers.
    ///
    /// # Errors
    ///
    /// Returns an error if reading, decompressing, or decoding the chunk fails.
    pub fn read_chunk(&mut self, index: usize) -> Result<DecodedChunk> {
        let chunk = self.read_chunk_proto(index)?;
        codec::decode_chunk(&chunk, &self.metadata, &self.limits)
    }

    /// Decodes only the selected layer rows from a chunk while still validating shared arc buffers.
    ///
    /// # Errors
    ///
    /// Returns an error if `layer_ids` is unsorted, duplicated, out of bounds, or decoding fails.
    pub fn read_chunk_layers(&mut self, index: usize, layer_ids: &[u32]) -> Result<DecodedChunk> {
        ensure!(
            layer_ids.windows(2).all(|v| v[0] < v[1])
                && layer_ids
                    .iter()
                    .all(|id| (*id as usize) < self.metadata.layers.len()),
            "layer selection must be sorted, unique and valid"
        );
        let mut chunk = self.read_chunk_proto(index)?;
        chunk
            .layers
            .retain(|l| layer_ids.binary_search(&l.layer_id).is_ok());
        codec::decode_chunk(&chunk, &self.metadata, &self.limits)
    }

    /// Retrieves one feature row without materializing the complete dataset.
    ///
    /// # Errors
    ///
    /// Returns an error if `layer_id` or `row` is out of range, missing, or chunk decoding fails.
    pub fn feature_at(&mut self, layer_id: u32, row: u64) -> Result<Feature> {
        let schema = self
            .metadata
            .layers
            .get(layer_id as usize)
            .context("invalid layer ID")?;
        ensure!(row < schema.feature_count, "feature index out of range");
        for index in 0..self.index.entries.len() {
            let mut chunk = self.read_chunk_proto(index)?;
            let start = chunk
                .layers
                .iter()
                .find(|l| {
                    l.layer_id == layer_id
                        && row >= l.row_start
                        && row - l.row_start < u64::from(l.feature_count)
                })
                .map(|l| l.row_start);
            if let Some(start) = start {
                chunk.layers.retain(|l| l.layer_id == layer_id);
                let decoded = codec::decode_chunk(&chunk, &self.metadata, &self.limits)?;
                return decoded
                    .layers
                    .into_iter()
                    .next()
                    .context("missing selected layer")?
                    .features
                    .into_iter()
                    .nth(usize::try_from(row - start)?)
                    .context("missing selected row");
            }
        }
        bail!("selected row is absent from chunk ranges")
    }

    /// Streams features from `indexes` and `layer_ids`; callback errors cancel immediately.
    ///
    /// # Errors
    ///
    /// Returns an error if selections are invalid, chunk rows are discontinuous, or `consume` fails.
    pub fn for_each_feature(
        &mut self,
        indexes: &[usize],
        layer_ids: &[u32],
        mut consume: impl FnMut(&proto::LayerSchema, Feature) -> Result<()>,
    ) -> Result<u64> {
        ensure!(
            indexes.windows(2).all(|v| v[0] < v[1]),
            "chunk selection must be sorted and unique"
        );
        ensure!(
            layer_ids.windows(2).all(|v| v[0] < v[1])
                && layer_ids
                    .iter()
                    .all(|id| (*id as usize) < self.metadata.layers.len()),
            "invalid layer selection"
        );
        let complete = indexes.len() == self.index.entries.len()
            && indexes.iter().copied().eq(0..self.index.entries.len());
        let mut rows = vec![0u64; self.metadata.layers.len()];
        let mut total = 0u64;
        for &index in indexes {
            let chunk = self.read_chunk_layers(index, layer_ids)?;
            for layer in chunk.layers {
                let row = &mut rows[layer.layer_id as usize];
                ensure!(
                    if complete {
                        *row == layer.row_start
                    } else {
                        *row <= layer.row_start
                    },
                    "invalid layer row sequence"
                );
                *row = layer
                    .row_start
                    .checked_add(layer.features.len() as u64)
                    .context("row overflow")?;
                for feature in layer.features {
                    consume(&self.metadata.layers[layer.layer_id as usize], feature)?;
                    total = total.checked_add(1).context("feature count overflow")?;
                }
            }
        }
        if complete {
            for &id in layer_ids {
                ensure!(
                    rows[id as usize] == self.metadata.layers[id as usize].feature_count,
                    "incomplete layer rows"
                );
            }
        }
        Ok(total)
    }

    /// Returns chunk indices whose bounding boxes intersect `bbox = [min_x, min_y, max_x, max_y]`.
    ///
    /// # Errors
    ///
    /// Returns an error if `bbox` contains non-finite values or has inverted bounds.
    pub fn query_bbox(&self, bbox: [f64; 4]) -> Result<Vec<usize>> {
        ensure!(
            bbox.iter().all(|v| v.is_finite()) && bbox[0] <= bbox[2] && bbox[1] <= bbox[3],
            "invalid query bbox"
        );
        let entries = &self.index.entries;
        Ok(self
            .tree
            .get_or_init(|| crate::spatial::PackedTree::build(entries))
            .query(entries, bbox))
    }

    /// Returns an empty [`Dataset`] skeleton preserving schema, metadata, and CRS provenance.
    ///
    /// # Errors
    ///
    /// Returns an error if metadata contains invalid dimensions, geometry types, or CRS fields.
    pub fn dataset_skeleton(&self) -> Result<Dataset> {
        let dimensions = Dimensions::try_from(self.metadata.dimensions)?;
        let schemas = self
            .metadata
            .layers
            .iter()
            .map(|s| Ok((s.name.clone(), LayerDefinition::try_from(s)?)))
            .collect::<Result<_>>()?;
        let layers = self
            .metadata
            .layers
            .iter()
            .map(|s| {
                Ok(Layer {
                    name: s.name.clone(),
                    geometry_type: GeometryKind::try_from(s.geometry_type)?,
                    features: vec![],
                })
            })
            .collect::<Result<_>>()?;
        let mut ds = Dataset {
            name: self.metadata.name.clone(),
            dimensions,
            metadata: self.metadata.metadata.clone(),
            schemas,
            layers,
            ..Default::default()
        };
        ds.set_reference(SpatialReference::from_proto(self.metadata.crs.as_ref())?)?;
        Ok(ds)
    }

    /// Decodes all chunks into an in-memory [`Dataset`].
    ///
    /// # Errors
    ///
    /// Returns an error if any chunk fails validation or the dataset exceeds resource limits.
    pub fn read_all(&mut self) -> Result<Dataset> {
        self.collect(&(0..self.index.entries.len()).collect::<Vec<_>>(), true)
    }

    /// Chunk-level spatial filtering: returns entire intersecting chunks without clipping features.
    ///
    /// # Errors
    ///
    /// Returns an error if `indexes` is unsorted, duplicated, or exceeds resource limits.
    pub fn read_selected(&mut self, indexes: &[usize]) -> Result<Dataset> {
        self.collect(indexes, false)
    }

    fn collect(&mut self, indexes: &[usize], complete: bool) -> Result<Dataset> {
        ensure!(
            indexes.windows(2).all(|v| v[0] < v[1]),
            "selected chunk indexes must be sorted and unique"
        );
        let mut ds = self.dataset_skeleton()?;
        let mut total = 0usize;
        let mut coordinates = 0usize;
        let mut estimated = 0usize;
        for index in indexes {
            let chunk = self.read_chunk(*index)?;
            for layer in chunk.layers {
                let target = &mut ds.layers[layer.layer_id as usize];
                if complete {
                    ensure!(
                        layer.row_start == target.features.len() as u64,
                        "layer row ranges are missing, reordered, or overlapping"
                    );
                }
                total = total
                    .checked_add(layer.features.len())
                    .context("feature count overflow")?;
                crate::budget::require(
                    total <= self.limits.max_features,
                    "full-dataset feature budget exceeded; iterate read_chunk instead",
                )?;
                for f in &layer.features {
                    let strings = f.properties.iter().try_fold(0usize, |n, (k, v)| {
                        n.checked_add(k.len())
                            .and_then(|n| n.checked_add(v.as_str().map_or(0, str::len)))
                            .context("string size overflow")
                    })?;
                    let id_bytes = match &f.id {
                        Some(FeatureId::String(s)) => s.len(),
                        _ => 0,
                    };
                    estimated = estimated
                        .checked_add(strings)
                        .and_then(|n| n.checked_add(id_bytes))
                        .context("memory estimate overflow")?;

                    let n = f.geometry.as_ref().map_or(0, Geometry::coordinate_count);
                    coordinates = coordinates
                        .checked_add(n)
                        .context("coordinate count overflow")?;
                    estimated = estimated
                        .checked_add(
                            n.checked_mul(48).context("memory estimate overflow")?
                                + f.properties.len() * 128
                                + 256,
                        )
                        .context("memory estimate overflow")?;
                }
                crate::budget::require(
                    coordinates <= self.limits.max_expanded_coordinates
                        && estimated <= self.limits.max_decoded_bytes,
                    "full-dataset memory budget exceeded; iterate read_chunk instead",
                )?;
                target.features.extend(layer.features);
            }
        }
        if complete {
            ensure!(
                ds.layers
                    .iter()
                    .zip(&self.metadata.layers)
                    .all(|(l, s)| l.features.len() as u64 == s.feature_count),
                "dataset row counts differ from metadata"
            );
        }
        Ok(ds)
    }

    /// Performs full structural validation, retaining only one decoded chunk at a time.
    ///
    /// # Errors
    ///
    /// Returns an error if any chunk fails decoding, row ranges disagree, or totals overflow.
    pub fn validate(&mut self) -> Result<ValidationReport> {
        let mut rows = vec![0u64; self.metadata.layers.len()];
        let mut report = ValidationReport {
            chunks: self.index.entries.len(),
            features: 0,
            arcs: 0,
            stored_coordinates: 0,
        };
        for i in 0..self.index.entries.len() {
            let chunk = self.read_chunk(i)?;
            report.arcs = report
                .arcs
                .checked_add(chunk.arc_count as u64)
                .context("arc total overflow")?;
            report.stored_coordinates = report
                .stored_coordinates
                .checked_add(chunk.stored_coordinates as u64)
                .context("coordinate total overflow")?;
            for layer in chunk.layers {
                let count = &mut rows[layer.layer_id as usize];
                ensure!(
                    *count == layer.row_start,
                    "layer row ranges are missing, reordered, or overlapping"
                );
                *count = count
                    .checked_add(layer.features.len() as u64)
                    .context("row total overflow")?;
                report.features = report
                    .features
                    .checked_add(layer.features.len() as u64)
                    .context("feature total overflow")?;
            }
        }
        ensure!(
            rows.iter()
                .zip(&self.metadata.layers)
                .all(|(n, s)| *n == s.feature_count),
            "dataset feature count differs from metadata"
        );
        Ok(report)
    }
}
