//! Frame compression codecs and bounded decompression.

use crate::{
    Error, Result,
    error::ensure,
    model::Limits,
    wire::{self, ShuffleDirection},
};
use std::{
    fmt,
    io::{Read, Write},
    str::FromStr,
};

/// Chunk frame compression codec or writer selection policy.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Compression {
    /// Uncompressed protobuf chunk payload.
    None = 0,
    /// Gzip frame compression.
    Gzip = 1,
    /// Brotli frame compression.
    Brotli = 2,
    /// Zstd frame compression.
    Zstd = 3,
    /// Byte-transposed coordinate words followed by Zstd compression.
    ShuffleZstd = 4,
    /// Writer policy only. Each emitted frame stores codec `3` or `4`, never `255`.
    AutoZstd = 255,
}

impl TryFrom<u8> for Compression {
    type Error = Error;

    fn try_from(v: u8) -> Result<Self> {
        match v {
            0 => Ok(Self::None),
            1 => Ok(Self::Gzip),
            2 => Ok(Self::Brotli),
            3 => Ok(Self::Zstd),
            4 => Ok(Self::ShuffleZstd),
            _ => Err(Error::unsupported_codec(format!(
                "unknown compression codec {v}"
            ))),
        }
    }
}

impl FromStr for Compression {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "none" => Ok(Self::None),
            "gzip" => Ok(Self::Gzip),
            "brotli" => Ok(Self::Brotli),
            "zstd" => Ok(Self::Zstd),
            "auto-zstd" => Ok(Self::AutoZstd),
            "shuffle-zstd" => Ok(Self::ShuffleZstd),
            _ => Err(Error::unsupported_codec(
                "compression must be none, gzip, brotli, zstd, shuffle-zstd, or auto-zstd",
            )),
        }
    }
}

impl fmt::Display for Compression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "none",
            Self::Gzip => "gzip",
            Self::Brotli => "brotli",
            Self::Zstd => "zstd",
            Self::AutoZstd => "auto-zstd",
            Self::ShuffleZstd => "shuffle-zstd",
        })
    }
}

pub(crate) fn compress(bytes: &[u8], codec: Compression) -> Result<Vec<u8>> {
    Ok(match codec {
        Compression::None => bytes.to_vec(),
        Compression::Gzip => {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(6));
            e.write_all(bytes)?;
            e.finish()?
        }
        Compression::Brotli => {
            let mut out = Vec::new();
            {
                let mut e = brotli::CompressorWriter::new(&mut out, 4096, 5, 22);
                e.write_all(bytes)?;
            };
            out
        }
        Compression::AutoZstd => {
            return Err(Error::unsupported_codec("auto-zstd is not a frame codec"));
        }
        Compression::Zstd | Compression::ShuffleZstd => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                zstd::stream::encode_all(std::io::Cursor::new(bytes), 3)?
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = bytes;
                return Err(Error::unsupported_codec(
                    "Zstd encoding is native-only; browser API is decode-only",
                ));
            }
        }
    })
}

pub(crate) fn decompress(
    bytes: &[u8],
    codec: Compression,
    expected: usize,
    limits: &Limits,
) -> Result<Vec<u8>> {
    ensure!(
        expected <= limits.max_proto_bytes,
        "decompressed payload size limit exceeded"
    );
    if codec == Compression::None {
        ensure!(
            bytes.len() == expected,
            "uncompressed frame length mismatch"
        );
        return Ok(bytes.to_vec());
    }
    let mut source: Box<dyn Read + '_> = match codec {
        Compression::Gzip => Box::new(flate2::read::MultiGzDecoder::new(bytes)),
        Compression::Brotli => Box::new(brotli::Decompressor::new(bytes, 4096)),
        Compression::AutoZstd => {
            return Err(Error::unsupported_codec("auto-zstd is not a frame codec"));
        }
        Compression::Zstd | Compression::ShuffleZstd => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut d = zstd::stream::read::Decoder::new(bytes)?;
                d.window_log_max(27)?;
                Box::new(d)
            }
            #[cfg(target_arch = "wasm32")]
            {
                crate::transport::check_zstd_window(bytes, limits)?;
                Box::new(
                    ruzstd::decoding::StreamingDecoder::new(bytes)
                        .map_err(|e| Error::format(format!("Zstd header: {e}")))?,
                )
            }
        }
        Compression::None => unreachable!(),
    };
    let mut out = Vec::new();
    source
        .by_ref()
        .take(expected as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() != expected {
        return Err(Error::format(
            "decompressed size differs from declared length",
        ));
    }
    let mut extra = [0];
    if source.read(&mut extra)? != 0 {
        return Err(Error::format("extra decompressed bytes"));
    }
    if codec == Compression::ShuffleZstd {
        wire::shuffle_coordinates(&mut out, limits, ShuffleDirection::Inverse)?;
    }
    Ok(out)
}
