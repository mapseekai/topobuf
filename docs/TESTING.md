# 测试与复现

验证分为 Rust 功能回归、数据库集成、浏览器运行时、独立协议与真实数据基准。各类结果由 [验证总览](VERIFICATION.md) 关联到具体执行记录。

## Rust 编译与功能回归

在项目根目录执行：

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

| 测试 | 覆盖能力 |
|---|---|
| tests/wkb.rs | 固定字节布局向量，XY/XYZ、大小端、EWKB SRID、ISO XYZ、六类几何与异常输入 |
| tests/lossless.rs | Float64 位模式、正负零、次正规数、极值、1 ULP、重复顶点与四种压缩 |
| tests/roundtrip.rs | 共享边、已有节点拆分、输入几何保持、跨层共享、Schema、64 位数据及局部读取 |
| tests/repairs.rs | 显式 Schema/Metadata、精度保护、空 XYZ/WKT、自适应拆批和可中断回调 |
| tests/security.rs | 截断、bit 变异、偏移、CRC、解压与展开预算、异常输入受控返回 |
| tests/browser_transport.rs | 目录与 frame、列式结构校验及资源限制 |

Python 独立脚本以 struct 产生 WKB/EWKB 输入，按六十四组方言、字节序、维度和压缩组合执行精确字节比较。CLI 脚本运行 Release 可执行文件，验证 Context、图层、64 位 ID、范围读取与原子输出保护。

## PostGIS 集成

使用可抛弃、已明确授权的隔离数据库，每次验证准备新的测试库：

```sh
export TOPOBUF_TEST_DATABASE_URL='postgresql://test_user:test_password@127.0.0.1:15432/postgres'
cargo test -p topobuf-postgis -- --ignored --nocapture
```

数据库用例通过显式环境变量启用，创建专用表、Domain 和空间参考记录。结果按实际执行单独计数，覆盖游标、Float64 字节、嵌套 Numeric Domain、明确类型空表和本地 SRID 与权威 CRS 映射。完成后清理隔离测试实例。

## 浏览器 TS/WASM

先按 [浏览器构建说明](BROWSER.md) 准备 wasm32 target 和匹配的 wasm-bindgen，再执行：

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm fixtures
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

主套件在 Chromium、Firefox、WebKit 中验证直接 WASM、Worker、六类几何、独立 TypedArray、BigInt、Range/ETag、队列和字节预算、取消重建、开发及生产资产。执行批次与日志见 [浏览器验证](BROWSER-VERIFICATION.md)。

独立 HTTP 服务套件使用真实构建后的 JS、WASM 与 Worker：

```sh
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

对应执行范围与结果见 [独立协议验证](BROWSER-CONTRACT-VERIFICATION.md)。

## 真实数据基准

| 数据 | 覆盖指标 | 复现入口 |
|---|---|---|
| building.geojson | 五格式体积、全量读取、导出、进程 RSS、XYZ 保真和 Arc 复用 | [building 步骤](../benchmarks/building/README.md) |
| lucc.geojson | 上述指标，以及坐标、属性、offsets、引用、字典、索引逐字节占用 | [LUCC 步骤](../benchmarks/lucc/README.md) |

源数据只读使用，产物写入各自的 `out/benchmark-*`。原生坐标始终保持原始 Float64 精度；各格式通过稳定要素标识对齐，再比较部件、环、有序坐标、属性键和值。

速度统计分为格式视图与完整对象还原。正式读取预热 2 次、测量 7 次，导出运行 3 次；均取中位数。输入已在内存的解码、热缓存文件读取、完整导出和进程 RSS 分开报告。GeoArrow 内部 Zstd 的本次指标范围为文件体积及原生解压后的保真。

相同 gzip-6 的整文件体积比较对应全量传输，独立 Chunk 压缩对应分段读取。不同格式的数值物理宽度、空间索引和默认安全校验路径随实现记录。原始数据 SHA-256、参数和精确字节表见 [基准总览](BENCHMARKS.md) 与 [机器可读资料](benchmarks/README.md)。

## 合成与历史向量

```sh
cargo run --release -p topobuf --example benchmark -- 64
```

该合成样例记录规则相邻面网格的单次编码、解码与文件体积，编码包括拓扑构建。结果按该样例独立解释。

历史 0.1 Golden 用于版本识别和迁移提示测试，0.2 Golden 用于原始 Float64 坐标存储校验；历史日志保留其原执行版本与环境，当前数值来源以各记录链接为准。
