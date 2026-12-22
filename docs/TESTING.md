# 测试与复现

本文汇总 Rust 回归、PostGIS 集成、浏览器 TS/WASM 测试和基准复现步骤。

## Rust 编译与功能回归

在仓库根目录执行：

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
cargo run --locked --release -p topobuf --example wkb_convert
```

| 测试 | 覆盖内容 |
|---|---|
| `tests/wkb.rs` | 固定字节向量、XY/XYZ、大小端、EWKB SRID、ISO XYZ、六类几何和异常输入 |
| `tests/lossless.rs` | Float64 位模式、正负零、次正规数、极值、1 ULP、重复顶点和五种压缩 |
| `tests/roundtrip.rs` | 共享边、已有节点拆分、跨层共享、Schema、64 位数据和局部读取 |
| `tests/repairs.rs` | 显式 Schema/Metadata、精度保护、空 XYZ/WKT、自适应拆批和回调取消 |
| `tests/security.rs` | 截断、bit 变异、偏移、CRC、解压与展开预算，以及畸形输入受控报错 |
| `tests/browser_transport.rs` | 目录与 frame、列式结构校验和资源限制 |
| `crates/topobuf-cli/tests/partition.rs` | `--partition spatial/layer/sequential` 与 `--spatial-sort` 分块模式 |

`scripts/verify_lossless.py` 用 Python `struct` 独立生成 WKB/EWKB 输入，按 80 组方言、字节序、维度和压缩组合逐字节核对输出。`scripts/smoke.py` 和 `scripts/verify_repairs.py` 直接调用 release 二进制，验证 Context、图层、64 位 ID、范围读取和原子输出保护。

## PostGIS 集成

准备一个可丢弃的隔离测试数据库，设置 `TOPOBUF_TEST_DATABASE_URL` 后运行：

```sh
# 在环境中将 TOPOBUF_TEST_DATABASE_URL 指向启用了 PostGIS 的临时库
cargo test --locked -p topobuf-postgis -- --ignored --nocapture
```

测试会自建表、Domain 和空间参考记录，验证游标、Float64 字节、嵌套 Numeric Domain、明确类型的空表以及本地 SRID 到权威 CRS 的映射。完成后请清理测试实例。

## 浏览器 TS/WASM

先按 [浏览器运行时](BROWSER.md) 装好 `wasm32` target 和匹配版本的 `wasm-bindgen`，再运行主套件：

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

主套件在 Chromium、Firefox 和 WebKit 上测试直接 WASM、Worker、六类几何、五种压缩（含 `shuffle-zstd`）、独立 TypedArray、BigInt、Range/ETag、队列与字节预算、取消重建以及开发和生产 Demo。`tests/browser/spatial.spec.ts` 验证 16 叉内存索引 `PackedTree`。

独立 HTTP 协议套件使用构建后的 JS、WASM 和 Worker：

```sh
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

## 基准复现

全部基准报告、机器可读数据与复现入口见 [基准报告总览](benchmarks/README.md)。各专项脚本位于 [building](../benchmarks/building/README.md)、[LUCC](../benchmarks/lucc/README.md) 和 [Natural Earth 流式写入](../scripts/benchmark_streams/README.md)。

合成相邻面网格的单次测试命令为：

```sh
cargo run --locked --release -p topobuf --example benchmark -- 64
```
