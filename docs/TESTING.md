# 测试与复现

本文汇总静态检查、Rust 测试套件、端到端校验脚本、PostGIS 实库测试、浏览器 Playwright 测试与基准复现命令。

## 1. 静态检查与 Rust 测试

在仓库根目录执行。

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p topobuf-wasm --target wasm32-unknown-unknown -- -D warnings
cargo test --locked --workspace
cargo build --locked --release --workspace
```

`cargo test --workspace` 会运行全部单元测试、集成测试与库根部 doctest，并跳过 5 项需要真实数据库的 PostGIS 用例。

| 测试位置 | 覆盖内容 |
| --- | --- |
| `src/error.rs`、`src/coordinates.rs`、`src/wire.rs`、`src/spool.rs` | 错误 `Send + Sync` 与分类保留、维度与非有限位模式保护、Protobuf 预检与未知字段跳过、外部排序与内存字节一致性 |
| `tests/wkb.rs` | 固定字节向量、XY/XYZ、大小端、EWKB SRID、ISO XYZ、六类几何与异常输入 |
| `tests/lossless.rs` | Float64 位模式、正负零、次正规数、极值、1 ULP、重复顶点与五种压缩 |
| `tests/roundtrip.rs` | 共享边、已有节点拆分、跨层共享、Schema、64 位数据与局部读取 |
| `tests/repairs.rs` | 显式 Schema/Metadata、精度保护、空 XYZ/WKT、自适应拆批与回调取消 |
| `tests/security.rs` | 截断、bit 变异、偏移、CRC、解压与展开预算，以及畸形输入受控报错 |
| `tests/browser_transport.rs` | 目录与帧解析、列式结构校验与资源限制 |
| `crates/topobuf-cli/tests/partition.rs` | `--partition spatial/layer/sequential` 与 `--spatial-sort` 分块模式 |
| `lib.rs` doctest | `Dataset` 构建、`encode` 与 `decode` 最小闭环示例 |

## 2. 端到端脚本校验

基于上一步生成的 release 二进制运行。

```sh
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
cargo run --locked --release -p topobuf --example wkb_convert
```

`scripts/verify_lossless.py` 用 Python `struct` 独立生成 WKB/EWKB 输入，按 80 组方言、字节序、维度与压缩组合逐字节核对输出。`scripts/smoke.py` 和 `scripts/verify_repairs.py` 验证 CLI 上下文、图层、64 位 ID、范围读取与原子输出保护。

## 3. PostGIS 实库测试

准备一个可丢弃的启用了 PostGIS 的测试数据库，设置 `TOPOBUF_TEST_DATABASE_URL` 后执行。

```sh
cargo test --locked -p topobuf-postgis -- --ignored --nocapture
```

用例会自建表、Domain 与空间参考记录，完成后请清理测试实例。

## 4. 浏览器 TS/WASM 测试

先按 [浏览器运行时](BROWSER.md) 装好 `wasm32-unknown-unknown` 与匹配版本的 `wasm-bindgen`，再运行主套件与独立 HTTP 协议套件。

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

## 5. 基准复现

全部基准报告与数据文件见 [基准报告总览](benchmarks/README.md)。各专项脚本位于 [building](../benchmarks/building/README.md)、[LUCC](../benchmarks/lucc/README.md) 与 [Natural Earth 流式写入](../scripts/benchmark_streams/README.md)。

合成相邻面网格单次测试命令如下。

```sh
cargo run --locked --release -p topobuf --example benchmark -- 64
```
