# 构建本地预览包

[English instructions](PREVIEW.md)

使用 Python 3.11 或更高版本。先按[命令行入门](../README.zh-CN.md)和[浏览器构建步骤](BROWSER.md)准备 Release 二进制文件、WASM 和 TypeScript 包。在仓库根目录运行以下命令。若 `out/preview/0.3.0-alpha.1/` 下已有同名产物目录，请先移走旧目录。

1. 按[测试说明](TESTING.md)运行 Rust 和命令行测试。默认 Rust 测试跳过五项数据库用例。每次测试都要新建一个启用了 PostGIS 的临时数据库。在环境中设置 `TOPOBUF_TEST_DATABASE_URL`，确认它指向临时库后运行以下命令。

```sh
cargo test --locked -p topobuf-postgis -- --ignored
```

2. 构建生产演示，运行两组浏览器测试。Linux 还需要安装 Playwright 的系统依赖。

```sh
pnpm typecheck:demo
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

3. 生成当前平台的命令行压缩包。脚本会编码两个相邻多边形并校验输出。

```sh
python3 scripts/package-preview.py native
```

4. 在 Linux 上用 Bash 验证四个 Rust 包，再生成 SDK 压缩包。若要包含本地未提交的改动，在第一条命令末尾加 `--allow-dirty`。

```sh
bash scripts/package-crates.sh
python3 scripts/package-preview.py sdk
(cd out/preview/0.3.0-alpha.1/native && sha256sum -c SHA256SUMS)
(cd out/preview/0.3.0-alpha.1/sdk && sha256sum -c SHA256SUMS)
```

脚本会解包 Rust 依赖，检查 CLI 和 WASM 能否使用这些依赖。随后在临时项目中安装两个 npm 包，读取一个使用压缩编号 4 的数据块。

5. 把 `sdk` 目录中的两个 `.tgz` 文件复制到应用根目录，再安装本地包。

```sh
npm install ./topobuf-js-0.3.0-alpha.1.tgz ./topobuf-worker-0.3.0-alpha.1.tgz
```

Cargo 和 npm 保持禁止发布的设置。[自动构建](../.github/workflows/preview.yml)由拉取请求或手动操作触发。工作流将产物保存在 Actions 中，不创建 GitHub Release，也不上传到包注册表。
