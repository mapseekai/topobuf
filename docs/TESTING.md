# 测试与复现

本文汇总 Rust 回归、PostGIS 集成、浏览器运行时、独立 HTTP 协议和真实数据基准的运行步骤。对应执行结果见 [验证总览](VERIFICATION.md)。

## Rust 编译与功能回归

在仓库根目录运行：

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
cargo run --release -p topobuf --example wkb_convert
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

`scripts/verify_lossless.py` 用 Python `struct` 独立生成 WKB/EWKB 输入，按 80 组方言、字节序、维度和压缩组合逐字节核对输出。`scripts/smoke.py` 与 `scripts/verify_repairs.py` 直接调用 release 二进制，验证 Context、图层、64 位 ID、范围读取和原子输出保护。

## PostGIS 集成

准备一个可丢弃的隔离测试数据库，通过环境变量启用被忽略的集成测试：

```sh
# 在环境中将 TOPOBUF_TEST_DATABASE_URL 指向启用了 PostGIS 的临时库
cargo test --locked -p topobuf-postgis -- --ignored --nocapture
```

测试会自建表、Domain 和空间参考记录，验证游标、Float64 字节、嵌套 Numeric Domain、明确类型的空表，以及本地 SRID 到权威 CRS 的映射。跑完后清理测试实例即可。

## 浏览器 TS/WASM

先按 [浏览器运行时文档](BROWSER.md) 装好 `wasm32` target 和匹配版本的 `wasm-bindgen`，再运行：

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

主套件在 Chromium、Firefox 和 WebKit 上测试直接 WASM、Worker、六类几何、五种压缩（含 `shuffle-zstd`）、独立 TypedArray、BigInt、Range/ETag、队列与字节预算、取消重建，以及开发和生产 Demo，`tests/browser/spatial.spec.ts` 另外验证 16 叉内存索引 `PackedTree`。具体批次与日志见 [浏览器验证](BROWSER-VERIFICATION.md)。

独立 HTTP 服务套件直接使用构建后的 JS、WASM 和 Worker：

```sh
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

运行范围与结果见 [浏览器交付与独立协议验证](BROWSER-CONTRACT-VERIFICATION.md)。

## 真实数据基准

| 数据集 | 测试内容 | 复现步骤 |
|---|---|---|
| `building.geojson` | 五种格式的体积、全量读取、导出、进程 RSS、XYZ 保真和 Arc 复用 | [building 步骤](../benchmarks/building/README.md) |
| `lucc.geojson` | 以上全部项目，另加坐标、属性、offsets、引用、字典和索引的逐字节分解 | [LUCC 步骤](../benchmarks/lucc/README.md) |

源数据只读使用，所有输出写入 `out/benchmark-*`。读取测试预热 2 次、测量 7 次，导出运行 3 次，均取中位数。报告中把内存解码、热缓存文件读取、完整导出和进程 RSS 分开统计。原始 SHA-256、测试参数和完整表格见 [基准总览](BENCHMARKS.md) 与 [基准资料目录](benchmarks/README.md)。

## 合成样例与历史向量

```sh
cargo run --release -p topobuf --example benchmark -- 64
```

该命令生成一个规则相邻面网格，输出单次编码（含拓扑构建）、解码耗时和文件体积。

历史 0.1 Golden 向量用于验证版本识别和迁移报错，0.2 Golden 向量用于校验原始 Float64 坐标存储。历史日志保留原执行时的版本与环境，不做重写。
