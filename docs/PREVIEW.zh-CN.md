# 构建本地预览包

[English instructions](PREVIEW.md)

前置条件为 Python `3.11+`，并已按 [命令行入门](../README.zh-CN.md) 与 [浏览器构建步骤](BROWSER.md) 完成构建。所有命令在仓库根目录执行。产物写入 `out/preview/0.3.0-alpha.1/`，重建前请先移走旧目录。

## 1. 运行 Rust 与 CLI 检查

默认 `cargo test` 会跳过五项实库 PostGIS 用例。

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
```

如需跑数据库测试，将 `TOPOBUF_TEST_DATABASE_URL` 指向可丢弃的 PostGIS 测试库后执行。

```sh
cargo test --locked -p topobuf-postgis -- --ignored
```

## 2. 构建演示并运行浏览器测试

在 Linux 上需先安装 Playwright 的系统依赖。

```sh
pnpm typecheck:demo
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

## 3. 打包原生 CLI 与 SDK 产物

打包当前平台的 CLI 二进制（脚本会顺带编码并校验相邻多边形示例）。

```sh
python3 scripts/package-preview.py native
```

在 Linux 或 Bash 4+ 环境校验四个 Rust crate 并打包 SDK（本地有未提交改动时在第一条命令末尾加 `--allow-dirty`）。

```sh
bash scripts/package-crates.sh
python3 scripts/package-preview.py sdk
(cd out/preview/0.3.0-alpha.1/native && sha256sum -c SHA256SUMS)
(cd out/preview/0.3.0-alpha.1/sdk && sha256sum -c SHA256SUMS)
```

脚本会解包验证 CLI 和 WASM 能否离线构建，并在临时项目里安装两个 npm 包并解码一个 codec `4` 数据块。把 `sdk` 目录中的两个 `.tgz` 复制到应用根目录后即可本地安装。

```sh
npm install ./topobuf-js-0.3.0-alpha.1.tgz ./topobuf-worker-0.3.0-alpha.1.tgz
```

Cargo 和 npm 目前保持禁止发布状态。[自动构建](../.github/workflows/preview.yml) 由 PR 或手动操作触发，产物仅保存在 GitHub Actions 中。
