# TopoBuf

[简体中文](README.zh-CN.md) · [CLI sample](docs/CLI.md) · [Browser guide](docs/BROWSER.en.md) · [Build a preview](docs/PREVIEW.md)

TopoBuf stores vector data in a binary file. It preserves the bits of each finite XY or XYZ coordinate, including signed zero. Lines and polygons can share a boundary within a chunk. Each chunk has its own string dictionary and compressed payload.

Version `0.3.0-alpha.1` is a local preview. The file header still identifies wire version `0.2`. The APIs and optional codecs can change. Keep your source data.

## Convert two polygons

Use Rust 1.92 or later and a C and C++ toolchain. On Debian or Ubuntu, install `build-essential`, `pkg-config`, and `libssl-dev`. Cargo supplies the Protobuf compiler. Run the commands in the repository root.

1. Build the CLI and check its version.

```sh
cargo build --release --locked --workspace
./target/release/topobuf --version
```

2. Encode the sample. Use a new output directory to avoid overwriting previous results.

```sh
mkdir -p out
./target/release/topobuf encode examples/adjacent.geojson out/adjacent.topobuf
./target/release/topobuf inspect out/adjacent.topobuf --verify
```

The validation report lists one chunk and two features. The source polygons share an edge.

3. Decode the file. Open `out/restored.geojson` in your GIS.

```sh
./target/release/topobuf decode out/adjacent.topobuf out/restored.geojson
```

The CLI preserves coordinate order, ring starts, and repeated vertices. JSON whitespace and number spelling can change. TopoBuf reads GeoJSON, TopoJSON, WKB, EWKB, and line-delimited records. The `postgis` command exports tables and queries. Run `./target/release/topobuf postgis --help` for the connection options.

## Choose the file layout

| Goal | Option | Effect |
|---|---|---|
| Share boundaries across layers | `--partition spatial` (default) | Groups nearby features from all layers by XY Morton key. Only features in the same chunk can share arcs. |
| Keep layers in separate chunks | `--partition layer` | Sorts each layer by Morton key. The older `--spatial-sort` flag selects this mode. |
| Keep the input order within each layer | `--partition sequential` | Writes each layer separately without spatial sorting. |
| Compare compressed sizes per chunk | `--compression auto-zstd` | Writes the smaller of Zstd and byte-shuffled Zstd. The writer compresses twice. |
| Force coordinate byte shuffling | `--compression shuffle-zstd` | Writes codec 4. Repeated coordinates can take more space. |

The default is Zstd. Both optional compression settings require a reader that accepts codec 4. Layers share one coordinate reference system and dimension count. Each layer has its own geometry type and property schema.

Both spatial modes change row numbers. Use explicit IDs to track features. Sorting moves whole features and preserves every coordinate bit. Set `EncodeOptions.partition` in Rust. The CLI accepts the same modes for `encode` and `postgis`. For NDJSON and PostGIS, the writer sorts batches in place in a single temporary file and merges them with buffered reads. Reserve disk space for the spool. See the [10-million-row benchmark](docs/benchmarks/EXTERNAL.md) and the [three-mode benchmark](docs/PARTITION-BENCHMARK.md).

## Use the SDKs

The Rust crate lives in `crates/topobuf`. Run `cargo run --locked -p topobuf --example wkb_convert` to convert an EWKB point. The example checks the original database SRID separately from the EPSG code.

The browser SDK can fetch visible chunks over HTTP. Follow the [browser guide](docs/BROWSER.en.md) to build the demo and configure range requests. The [preview guide](docs/PREVIEW.md) covers local package installation, compatibility checks, and tests.

## Reference

- [Protobuf schema](crates/topobuf/proto/topobuf.proto)
- [Wire layout in Chinese](docs/FORMAT.md)
- [Spatial benchmarks in Chinese](docs/SPATIAL-BENCHMARK.md)
- [Change log](CHANGELOG.md)
- [Apache License 2.0](LICENSE)
