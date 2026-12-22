# TopoBuf

[简体中文](README.zh-CN.md) · [CLI guide](docs/CLI.md) · [Browser guide](docs/BROWSER.en.md) · [Build a preview](docs/PREVIEW.md)

TopoBuf stores vector geometry in a binary container (wire `0.2`) that preserves the exact IEEE-754 bits of every finite XY or XYZ coordinate, including signed zero. Lines and polygons share exact vertex-aligned arcs inside each chunk. Every chunk carries its own string dictionary, columnar attributes, CRC32C checksum, and compressed payload.

Version `0.3.0-alpha.1` is a local preview. APIs and optional codecs may change, so keep your source data.

## Quick start

Install Rust 1.92 or later and a C toolchain (used by `zstd-sys` to compile bundled `libzstd`). On Debian or Ubuntu, install `build-essential`, `pkg-config`, and `libssl-dev` (needed by `native-tls` in `topobuf-postgis`). Pre-generated Protobuf bindings are checked into `crates/topobuf/src/proto.rs`, so daily builds do not require `protoc`.

Run these commands from the repository root.

```sh
cargo build --release --locked --workspace
export PATH="$PWD/target/release:$PATH"
topobuf --version
```

You can also run `cargo install --locked --path crates/topobuf-cli` to put `topobuf` on your `PATH`.

Encode the bundled sample, verify every chunk, and decode it back to GeoJSON.

```sh
mkdir -p out
topobuf encode examples/adjacent.geojson out/adjacent.topobuf
topobuf inspect out/adjacent.topobuf --verify
topobuf decode out/adjacent.topobuf out/restored.geojson
```

`inspect --verify` reports one chunk and two features whose source polygons share an edge. Existing files stay untouched unless you pass `--force`. TopoBuf reads GeoJSON, TopoJSON, WKB, EWKB, and line-delimited records, and `topobuf postgis --help` lists database export flags.

## Layout and compression

| Goal | Flag | Behavior |
| --- | --- | --- |
| Share boundaries across layers | `--partition spatial` (default) | Groups nearby features from all layers by XY Morton key. |
| Keep layers in separate chunks | `--partition layer` | Sorts each layer independently (alias `--spatial-sort`). |
| Preserve input order per layer | `--partition sequential` | Writes each layer in input order without sorting. |
| Pick smaller Zstd frame per chunk | `--compression auto-zstd` | Compares Zstd and byte-shuffled Zstd (codec `4`) and writes the smaller frame. |
| Force coordinate byte shuffling | `--compression shuffle-zstd` | Always writes codec `4`. Repeated coordinates can expand. |

Zstd is the default codec. Both shuffling options emit codec `4`, which requires an updated reader. Spatial sorting moves whole features without altering coordinate bits, so track features with explicit IDs. For NDJSON and PostGIS streams, the writer sorts batches in one temporary file and merges them with bounded buffers.

## SDKs

- **Rust.** The core crate lives in `crates/topobuf`. Run `cargo run --locked -p topobuf --example wkb_convert` to convert an EWKB point and see `source_srid` kept separate from `EPSG`.
- **Browser.** `@topobuf/js` and `@topobuf/worker` decode chunks into JS-owned TypedArrays over HTTP Range requests with a lazy 16-way chunk index. See the [browser guide](docs/BROWSER.en.md).

## Documentation

- [Documentation index (Chinese)](docs/README.md)
- [Format specification (Chinese)](docs/FORMAT.md)
- [Architecture and budgets (Chinese)](docs/ARCHITECTURE.md)
- [Benchmarks overview (Chinese)](docs/benchmarks/README.md)
- [Local preview packaging](docs/PREVIEW.md)
- [Change log (Chinese)](CHANGELOG.md)
- [Apache License 2.0](LICENSE)
