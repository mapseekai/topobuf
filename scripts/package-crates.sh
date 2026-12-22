#!/usr/bin/env bash
# Resolve unpublished workspace dependencies locally. Check extracted archives below.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(python3 -c 'import json; print(json.load(open("package.json"))["version"])')
target=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
cargo fetch --locked
for name in topobuf topobuf-postgis topobuf-cli topobuf-wasm; do
    cmp LICENSE "crates/$name/LICENSE"
    patches=()
    if [[ $name != topobuf ]]; then
        patches+=(--config "patch.crates-io.topobuf.path='$PWD/crates/topobuf'")
    fi
    if [[ $name == topobuf-cli ]]; then
        patches+=(--config "patch.crates-io.topobuf-postgis.path='$PWD/crates/topobuf-postgis'")
    fi
    cargo package --offline --locked -p "$name" "${patches[@]}" "$@"
    cmp LICENSE "$target/package/$name-$version/LICENSE"
done
cmp crates/topobuf/proto/topobuf.proto "$target/package/topobuf-$version/proto/topobuf.proto"
for name in topobuf-cli topobuf-wasm; do
    deps=(--config "patch.crates-io.topobuf.path='$target/package/topobuf-$version'")
    if [[ $name == topobuf-cli ]]; then
        deps+=(--config "patch.crates-io.topobuf-postgis.path='$target/package/topobuf-postgis-$version'")
    fi
    cargo check --offline --target-dir "$target" "${deps[@]}" \
        --manifest-path "$target/package/$name-$version/Cargo.toml"
done
