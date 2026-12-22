# Build a local TopoBuf preview

[中文步骤](PREVIEW.zh-CN.md)

Prerequisites: Python `3.11+`, completed [CLI build](../README.md), and completed [browser build](BROWSER.en.md). Run every command from the repository root. Outputs go to `out/preview/0.3.0-alpha.1/`, so move any previous directory aside before rebuilding.

## 1. Run Rust and CLI checks

The default Cargo run skips five live PostGIS tests.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
```

To run the ignored database tests, point `TOPOBUF_TEST_DATABASE_URL` at a fresh, disposable PostGIS database.

```sh
cargo test --locked -p topobuf-postgis -- --ignored
```

## 2. Build the demo and run browser suites

On Linux, install Playwright's system dependencies first.

```sh
pnpm typecheck:demo
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

## 3. Package native CLI and SDK archives

Package the CLI archive and verify its digest on Linux with `sha256sum`.

```sh
python3 scripts/package-preview.py native
(cd out/preview/0.3.0-alpha.1/native && sha256sum -c SHA256SUMS)
```

On Linux with Bash 4+, verify the four Rust crates and assemble the SDK archives. Pass `--allow-dirty` to `package-crates.sh` if you have uncommitted local changes.

```sh
bash scripts/package-crates.sh
python3 scripts/package-preview.py sdk
(cd out/preview/0.3.0-alpha.1/sdk && sha256sum -c SHA256SUMS)
```

The `sdk` directory contains four Rust archives, two npm tarballs, a demo archive, and a documentation archive. Packaging also installs both npm tarballs into a scratch project and decodes a codec `4` chunk. Install them in an app with `npm install`.

```sh
npm install ./topobuf-js-0.3.0-alpha.1.tgz ./topobuf-worker-0.3.0-alpha.1.tgz
```

Registry publishing stays disabled. The [preview workflow](../.github/workflows/preview.yml) runs on pull requests or manual dispatch and keeps artifacts in GitHub Actions without creating a release.
