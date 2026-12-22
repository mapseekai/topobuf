//! Chunk-local shared topology, bounded binary I/O, and GIS interchange.
//!
//! # Example
//!
//! ```
//! use topobuf::{
//!     decode, encode, Compression, Dataset, Dimensions, EncodeOptions, Feature, Geometry,
//!     GeometryKind, Layer, Limits,
//! };
//!
//! let mut dataset = Dataset {
//!     name: "example".into(),
//!     dimensions: Dimensions::Xy,
//!     srid: Some(4326),
//!     layers: vec![Layer {
//!         name: "points".into(),
//!         geometry_type: GeometryKind::Point,
//!         features: vec![Feature::new(Geometry::Point(Some([1.0, 2.0, 0.0])))],
//!     }],
//!     ..Default::default()
//! };
//! dataset.resolve_schemas(&Limits::default())?;
//!
//! let options = EncodeOptions {
//!     compression: Compression::None,
//!     ..Default::default()
//! };
//! let bytes = encode(&dataset, &options)?;
//! let decoded = decode(&bytes, &Limits::default())?;
//! assert_eq!(decoded.feature_count(), 1);
//! # Ok::<(), topobuf::Error>(())
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod budget;
pub mod codec;
pub mod columnar;
mod columns;
mod container;
mod coordinates;
mod error;
pub mod geojson;
mod model;
mod numbers;
pub mod proto;
mod reference;
mod spatial;
pub mod spool;
pub mod topojson;
mod topology;
pub mod transport;
mod wire;
pub mod wkb;

#[doc(inline)]
pub use container::{
    Compression, EncodeOptions, FOOTER_SIZE, FRAME_SIZE, HEADER_SIZE, MAX_COMPRESSED_OVERHEAD,
    MAX_FRAME_OVERHEAD, Reader, ValidationReport, Writer, decode, encode, write_dataset,
};
#[doc(inline)]
pub use error::{Error, Result};
#[doc(inline)]
pub use model::{
    BitCoord, Coord, Dataset, Dimensions, Feature, FeatureId, Geometry, GeometryKind, IdKind,
    Layer, Limits, Properties, validate_geometry,
};
#[doc(inline)]
pub use reference::{Authority, LayerDefinition, SpatialReference};
#[doc(inline)]
pub use spatial::{Partition, sort_dataset};
