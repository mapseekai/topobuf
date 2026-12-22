//! Chunk-local shared topology, bounded binary I/O, and GIS interchange.
#![forbid(unsafe_code)]
pub mod budget;
pub mod codec;
pub mod columnar;
pub mod columns;
pub mod container;
pub mod coordinates;
pub mod geojson;
pub mod model;
mod numbers;
pub mod reference;
pub mod transport;
pub use reference::{Authority, LayerDefinition, SpatialReference};
pub mod spatial;
pub mod spool;
pub mod topojson;
pub mod topology;
pub mod wire;
pub mod wkb;

pub mod proto {
    include!(concat!(env!("OUT_DIR"), "/topobuf.v2.rs"));
}

pub use anyhow::{Error, Result};
pub use container::{decode, encode, write_dataset, Compression, EncodeOptions, Reader, Writer};
pub use model::*;
pub use spatial::Partition;
