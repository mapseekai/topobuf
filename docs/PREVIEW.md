# Build a local TopoBuf preview

[中文步骤](PREVIEW.zh-CN.md)

Use Python 3.11 or later, and finish the [CLI build](../README.md) and [browser build](BROWSER.en.md) first. Run every command from the repository root. Outputs land under `out/preview/0.3.0-alpha.1/`, so move any old directory aside before rebuilding.

1. Run the Rust and CLI checks. The default Cargo run skips five live PostGIS tests.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
```

2. Point `TOPOBUF_TEST_DATABASE_URL` at a fresh, disposable PostGIS database and run the ignored database tests. They create tables, domains, and a spatial reference entry.

```sh
cargo test --locked -p topobuf-postgis -- --ignored
```

3. Build the production demo and run both browser suites. On Linux, install Playwright's system dependencies first.

```sh
pnpm typecheck:demo
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

4. Pack the CLI archive and check its digest on Linux with `sha256sum`.

```sh
python3 scripts/package-preview.py native
(cd out/preview/0.3.0-alpha.1/native && sha256sum -c SHA256SUMS)
```

5. On Linux with Bash, verify the four Rust crates and assemble the SDK archives. Pass `--allow-dirty` to the first script if you have uncommitted local changes. The script resolves unpublished dependencies locally and checks both the CLI and WASM adapter against the unpacked crates.

```sh
bash scripts/package-crates.sh
python3 scripts/package-preview.py sdk
(cd out/preview/0.3.0-alpha.1/sdk && sha256sum -c SHA256SUMS)
```

The `sdk` directory holds four Rust archives, two npm tarballs, a demo archive, and a documentation archive. Packaging also installs the two npm tarballs into a scratch project and decodes a codec 4 chunk. To use the browser SDK in your app, copy both tarballs into your project and install them.

```sh
npm install ./topobuf-js-0.3.0-alpha.1.tgz ./topobuf-worker-0.3.0-alpha.1.tgz
```

Registry publishing stays disabled. The [preview workflow](../.github/workflows/preview.yml) runs on pull requests or manual dispatch and keeps artifacts in Actions without publishing to a registry or creating a GitHub Release.
