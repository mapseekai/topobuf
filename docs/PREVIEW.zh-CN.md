# 构建本地预览包

[English instructions](PREVIEW.md)

需要 Python 3.11 或更高版本。开始前先按 [命令行入门](../README.zh-CN.md) 和 [浏览器构建步骤](BROWSER.md) 编好 Release 二进制、WASM 和 TypeScript 包。所有命令都在仓库根目录执行。如果 `out/preview/0.3.0-alpha.1/` 下已有同名目录，请先移走旧目录再重建。

1. 按 [测试说明](TESTING.md) 跑完 Rust 和命令行测试。默认 `cargo test` 会跳过五项数据库用例，需要另建一个启用 PostGIS 的临时库，在环境变量里把 `TOPOBUF_TEST_DATABASE_URL` 指向它，然后运行：

```sh
cargo test --locked -p topobuf-postgis -- --ignored
```

2. 构建生产演示并跑完两组浏览器测试。在 Linux 上需先装好 Playwright 的系统依赖。

```sh
pnpm typecheck:demo
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

3. 打包当前平台的命令行二进制。脚本会顺带编码两个相邻多边形并校验输出。

```sh
python3 scripts/package-preview.py native
```

4. 在 Linux 上用 Bash 校验四个 Rust 包并打包 SDK。如果本地还有未提交的改动，在第一条命令末尾加上 `--allow-dirty`。

```sh
bash scripts/package-crates.sh
python3 scripts/package-preview.py sdk
(cd out/preview/0.3.0-alpha.1/native && sha256sum -c SHA256SUMS)
(cd out/preview/0.3.0-alpha.1/sdk && sha256sum -c SHA256SUMS)
```

脚本会解包 Rust 依赖并验证 CLI 和 WASM 能否正常构建，随后在临时项目里安装两个 npm 包并解码一个 codec 4 数据块。

5. 把 `sdk` 目录中的两个 `.tgz` 文件复制到你的应用根目录，然后本地安装：

```sh
npm install ./topobuf-js-0.3.0-alpha.1.tgz ./topobuf-worker-0.3.0-alpha.1.tgz
```

Cargo 和 npm 目前保持禁止发布状态。[自动构建](../.github/workflows/preview.yml) 由 PR 或手动操作触发，产物只保存在 GitHub Actions 里，不会创建 Release，也不会上传到包注册表。
