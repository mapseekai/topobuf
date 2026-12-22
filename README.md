# TopoBuf

[简体中文](README.zh-CN.md) · [CLI sample](docs/CLI.md) · [Browser guide](docs/BROWSER.en.md) · [Build a preview](docs/PREVIEW.md)

TopoBuf stores vector geometry in a binary file that keeps the exact bits of every finite XY or XYZ coordinate, including signed zero. Lines and polygons can share boundaries inside a chunk, and each chunk carries its own string dictionary and compressed payload.

Version `0.3.0-alpha.1` is a local preview. Its file header still reports wire version `0.2`, and APIs or optional codecs may change, so keep your source data.

## Convert two polygons

Install Rust 1.92 or later along with a C and C++ toolchain. On Debian or Ubuntu, add `build-essential`, `pkg-config`, and `libssl-dev`. Cargo supplies the Protobuf compiler. Run all commands from the repository root.

1. Build the CLI and print its version.

```sh
cargo build --release --locked --workspace
export PATH="$PWD/target/release:$PATH"
topobuf --version
```

You can also run `cargo install --locked --path crates/topobuf-cli` to put `topobuf` on your `PATH`.

2. Encode the sample into a fresh output directory and verify the result.

```sh
mkdir -p out
topobuf encode examples/adjacent.geojson out/adjacent.topobuf
topobuf inspect out/adjacent.topobuf --verify
```

The report lists one chunk and two features whose source polygons share an edge.

3. Decode the file back to GeoJSON and open `out/restored.geojson` in your GIS.

```sh
topobuf decode out/adjacent.topobuf out/restored.geojson
```

Coordinate order, ring starts, and repeated vertices stay intact, though JSON whitespace and number formatting can change. TopoBuf reads GeoJSON, TopoJSON, WKB, EWKB, and line-delimited records, and the `postgis` subcommand exports tables or queries. Run `topobuf postgis --help` for connection options.

## Choose the file layout

| Goal | Option | Effect |
|---|---|---|
| Share boundaries across layers | `--partition spatial` (default) | Groups nearby features from all layers by XY Morton key. Only features in the same chunk can share arcs. |
| Keep layers in separate chunks | `--partition layer` | Sorts each layer by Morton key. The older `--spatial-sort` flag selects this mode. |
| Keep the input order within each layer | `--partition sequential` | Writes each layer separately without spatial sorting. |
| Compare compressed sizes per chunk | `--compression auto-zstd` | Writes the smaller of Zstd and byte-shuffled Zstd, compressing each chunk twice. |
| Force coordinate byte shuffling | `--compression shuffle-zstd` | Writes codec 4. Repeated coordinates can take more space. |

Zstd is the default. Both optional shuffling modes require a reader that supports codec 4. Layers share a single coordinate reference system and dimension count, while each layer defines its own geometry type and property schema.

Both spatial modes reorder rows, so track features with explicit IDs. Sorting only moves whole features and preserves every coordinate bit. In Rust, set `EncodeOptions.partition`; the CLI accepts the same modes for `encode` and `postgis`. For NDJSON and PostGIS streams, the writer sorts batches inside one temporary file and merges them with buffered reads, so reserve disk space for the spool. See the [10-million-row benchmark](docs/benchmarks/EXTERNAL.md) and the [three-mode benchmark](docs/benchmarks/PARTITION.md).

## Use the SDKs

The Rust crate lives in `crates/topobuf`. Run `cargo run --locked -p topobuf --example wkb_convert` to convert an EWKB point and inspect its source database SRID separately from its EPSG code.

The browser SDK fetches only visible chunks over HTTP. Follow the [browser guide](docs/BROWSER.en.md) to build the demo and configure range requests, or read the [preview guide](docs/PREVIEW.md) for local packaging, compatibility checks, and tests.

## Reference

- [Protobuf schema](crates/topobuf/proto/topobuf.proto)
- [Wire layout in Chinese](docs/FORMAT.md)
- [Spatial benchmarks in Chinese](docs/benchmarks/SPATIAL.md)
- [Benchmarks overview in Chinese](docs/benchmarks/README.md)
- [Change log](CHANGELOG.md)
- [Apache License 2.0](LICENSE)
