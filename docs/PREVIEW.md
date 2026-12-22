# Build a local TopoBuf preview

[中文步骤](PREVIEW.zh-CN.md)

Use Python 3.11 or later. Follow the [CLI build](../README.md) and [browser build](BROWSER.en.md) first. Run each command in the repository root. The scripts keep packages under `out/preview/0.3.0-alpha.1/`. Move any existing output directory before you rebuild.

1. Run the Rust and CLI checks. The standard Rust run skips five live PostGIS tests.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
```

2. Create a disposable database with PostGIS enabled. Set `TOPOBUF_TEST_DATABASE_URL` in the environment. The tests create tables, domains and a spatial reference entry. Use a fresh database for each run.

```sh
cargo test --locked -p topobuf-postgis -- --ignored
```

3. Build the production demo and run both browser suites. On Linux, install the system dependencies for Playwright first.

```sh
pnpm typecheck:demo
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

4. Create the CLI archive. On Linux, verify it with `sha256sum`.

```sh
python3 scripts/package-preview.py native
(cd out/preview/0.3.0-alpha.1/native && sha256sum -c SHA256SUMS)
```

5. Use Bash on Linux to verify the four Rust packages and assemble the SDKs. For uncommitted local changes, add `--allow-dirty` to the first command. The script resolves unpublished dependencies locally. It checks the CLI and WASM adapter against the extracted Rust packages.

```sh
bash scripts/package-crates.sh
python3 scripts/package-preview.py sdk
(cd out/preview/0.3.0-alpha.1/sdk && sha256sum -c SHA256SUMS)
```

The SDK directory contains four Rust archives, two npm tarballs, a demo archive and a documentation archive. The script installs the npm pair in a temporary project and decodes a codec 4 chunk. To use the browser SDK in your app, copy both tarballs into your project and run this command.

```sh
npm install ./topobuf-js-0.3.0-alpha.1.tgz ./topobuf-worker-0.3.0-alpha.1.tgz
```

The registry publish flags remain disabled. The [workflow](../.github/workflows/preview.yml) runs on pull requests or manual dispatch. It retains build artifacts in Actions. It has no registry or GitHub Release step.
