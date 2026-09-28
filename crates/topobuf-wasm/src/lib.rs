//! Browser binding: owned TypedArrays, no Feature expansion or borrowed WASM pointers.
#![forbid(unsafe_code)]
mod output;
use js_sys::Uint8Array;
use serde::{Deserialize, Serialize};
use topobuf::{proto, transport, Limits};
use wasm_bindgen::prelude::*;

fn error(e: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&e.to_string()).into()
}
fn js<T: Serialize + ?Sized>(v: &T) -> Result<JsValue, JsValue> {
    v.serialize(
        &serde_wasm_bindgen::Serializer::new()
            .serialize_maps_as_objects(true)
            .serialize_missing_as_null(true)
            .serialize_large_number_types_as_bigints(true),
    )
    .map_err(error)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BrowserLimits {
    max_chunk_bytes: Option<usize>,
    max_decoded_bytes: Option<usize>,
    max_features: Option<usize>,
    max_arcs: Option<usize>,
    max_coordinates: Option<usize>,
    max_expanded_coordinates: Option<usize>,
    max_strings: Option<usize>,
    max_chunks: Option<usize>,
    max_layers: Option<usize>,
    max_properties: Option<usize>,
}
fn limits(value: JsValue) -> Result<Limits, JsValue> {
    let o: BrowserLimits = if value.is_undefined() || value.is_null() {
        BrowserLimits::default()
    } else {
        serde_wasm_bindgen::from_value(value).map_err(error)?
    };
    let mut l = Limits {
        max_decoded_bytes: 256 * 1024 * 1024,
        max_chunks: 100_000,
        ..Limits::default()
    };
    macro_rules! set {
        ($field:ident,$value:expr,$cap:expr) => {
            if let Some(v) = $value {
                if v == 0 || v > $cap {
                    return Err(error(concat!(
                        stringify!($field),
                        " is outside browser limits"
                    )));
                }
                l.$field = v;
            }
        };
    }
    set!(max_proto_bytes, o.max_chunk_bytes, 64 * 1024 * 1024);
    set!(max_decoded_bytes, o.max_decoded_bytes, 512 * 1024 * 1024);
    set!(max_features, o.max_features, 4_000_000);
    set!(max_arcs, o.max_arcs, 4_000_000);
    set!(max_coordinates, o.max_coordinates, 16_000_000);
    set!(
        max_expanded_coordinates,
        o.max_expanded_coordinates,
        32_000_000
    );
    set!(max_strings, o.max_strings, 4_000_000);
    set!(max_chunks, o.max_chunks, 1_000_000);
    set!(max_layers, o.max_layers, 65_536);
    set!(max_properties, o.max_properties, 4096);
    Ok(l)
}
fn bounded_bytes(input: &Uint8Array, max: usize) -> Result<Vec<u8>, JsValue> {
    if input.length() as usize > max {
        return Err(error("input byte budget exceeded"));
    }
    Ok(input.to_vec())
}

#[wasm_bindgen]
pub fn metadata_length(header: Uint8Array, options: JsValue) -> Result<u32, JsValue> {
    let l = limits(options)?;
    let h = bounded_bytes(&header, 16)?;
    transport::metadata_length(&h, &l)
        .map(|n| n as u32)
        .map_err(error)
}
#[wasm_bindgen]
pub fn footer_info(tail: Uint8Array, file_size: u64, options: JsValue) -> Result<JsValue, JsValue> {
    let l = limits(options)?;
    let bytes = bounded_bytes(&tail, 24)?;
    js(&transport::footer(&bytes, file_size, &l).map_err(error)?)
}

/// Holds only the verified catalog. JS owns file/network I/O and chunk caching.
#[wasm_bindgen]
pub struct WasmDecoder {
    metadata: proto::DatasetMetadata,
    index: proto::ChunkIndex,
    limits: Limits,
}
#[wasm_bindgen]
impl WasmDecoder {
    #[wasm_bindgen(constructor)]
    pub fn new(
        prefix: Uint8Array,
        footer: Uint8Array,
        index: Uint8Array,
        file_size: u64,
        options: JsValue,
    ) -> Result<WasmDecoder, JsValue> {
        let limits = limits(options)?;
        let prefix = bounded_bytes(&prefix, limits.max_proto_bytes + 16)?;
        let footer = bounded_bytes(&footer, 24)?;
        let bytes = bounded_bytes(&index, limits.max_proto_bytes)?;
        let (metadata, index) =
            transport::catalog(&prefix, &footer, &bytes, file_size, &limits).map_err(error)?;
        Ok(Self {
            metadata,
            index,
            limits,
        })
    }
    pub fn metadata(&self) -> Result<JsValue, JsValue> {
        js(&self.metadata)
    }
    pub fn index(&self) -> Result<JsValue, JsValue> {
        js(&self.index.entries)
    }
    pub fn decode_chunk(&self, position: u32, frame: Uint8Array) -> Result<JsValue, JsValue> {
        let entry = self
            .index
            .entries
            .get(position as usize)
            .ok_or_else(|| error("chunk index out of range"))?;
        if u64::from(frame.length()) != entry.length {
            return Err(error("frame/index length mismatch"));
        }
        let bytes = bounded_bytes(&frame, self.limits.max_proto_bytes * 2 + 1056)?;
        let chunk = transport::chunk(&bytes, entry, &self.metadata, &self.limits).map_err(error)?;
        output::chunk(&chunk, &self.metadata)
    }
}
