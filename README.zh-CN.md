# TopoBuf

[English](README.md) · [本地预览包](docs/PREVIEW.zh-CN.md) · [Apache-2.0 许可证](LICENSE)

TopoBuf 0.3.0-alpha.1 是一种面向空间数据传输的二进制拓扑格式，wire 版本为 0.2。坐标直接按原始 `f64` 位模式存储，支持块内共享 Arc、列式属性、独立 Chunk 压缩与尾部索引，同时提供 Rust 转换工具和浏览器 TypeScript/WASM 读取接口。

当前版本是本地技术预览版，接口和可选压缩方式仍可能调整，请保留好源数据。

## 核心能力

| 能力 | 说明 |
|---|---|
| 坐标保真 | 有限 XY/XYZ 坐标逐位保存 Float64 位模式，保留正负零、重复顶点、环起点与方向 |
| 几何类型 | 支持 Point、MultiPoint、LineString、MultiLineString、Polygon、MultiPolygon，区分 NULL 与 EMPTY |
| 共享拓扑 | 在单个 Chunk 内共享位模式完全一致的 Arc，按方向引用还原原始有序坐标 |
| 数据上下文 | 保留显式 Schema、元数据、图层顺序、空图层、EPSG/WKT 与源 SRID |
| 属性列 | 支持标量属性、字符串字典、存在性与 NULL 位图，以及 64 位 ID 和整数 |
| 文件组织 | 独立 Chunk，支持 NONE、Gzip、Brotli、Zstd 和 ShuffleZstd 压缩，带 CRC32C 校验、尾部索引与局部读取 |
| 格式转换 | 双向转换 WKB/EWKB、GeoJSON、TopoJSON，并支持从 PostGIS 表、视图和查询导出 |
| 浏览器读取 | 支持 URL、File、Blob、ArrayBuffer、Uint8Array 和 HTTP Range，返回独立 TypedArray，支持有界 Worker |

## 快速开始

需要 Rust 1.92 或更高版本和 C/C++ 工具链。在 Debian 或 Ubuntu 上先安装 `build-essential`、`pkg-config` 和 `libssl-dev`。PostGIS 适配器使用系统 TLS，Protobuf 编译器由 `protoc-bin-vendored` 提供。

```sh
cargo build --release --locked --workspace
mkdir -p out
./target/release/topobuf encode examples/adjacent.geojson out/adjacent.topobuf
./target/release/topobuf inspect out/adjacent.topobuf --verify
./target/release/topobuf decode out/adjacent.topobuf out/adjacent.geojson
```

示例包含两个相邻多边形，校验结果应为一个块、两个要素。CLI 会先写到同目录的临时文件，完成后再原子替换目标文件。默认不覆盖已有文件，需要覆盖时显式加上 `--force`。

### 选择分块方式与无损压缩

```sh
./target/release/topobuf encode examples/adjacent.geojson out/spatial.topobuf --partition spatial --compression auto-zstd
./target/release/topobuf inspect out/spatial.topobuf --verify
```

| 分块参数 | 写入方式 | 适用场景 |
|---|---|---|
| `--partition spatial`（默认） | 所有图层按 XY 包围盒中心联合排序，同块内可跨图层共享 Arc | 多个图层共用边界 |
| `--partition layer` | 每个图层独立排序和分块，兼容旧参数 `--spatial-sort` | 按图层读取 |
| `--partition sequential` | 逐层按输入顺序分块 | 依赖原始图层内行号 |

前两种模式会改变行号，请用显式 ID 追踪要素。三种模式都会保留要素内的顶点顺序和全部坐标位。Rust 中通过 `EncodeOptions.partition` 指定模式，`encode` 和 `postgis` 使用相同参数。NDJSON 与 PostGIS 都在同一个临时文件里分批排序，再按顺序回读归并，需要为临时文件留出磁盘空间。详情见 [千万行写入测试](docs/benchmarks/EXTERNAL.md) 和 [三种分块方式实测](docs/PARTITION-BENCHMARK.md)。

默认压缩方式是 Zstd。`auto-zstd` 会逐块比较普通 Zstd 和坐标字节重排后的 Zstd（`shuffle-zstd`），留下更小的结果，代价是多压缩一次。两种方式都保留全部坐标位，但读取 codec 4 帧需要使用新版读取器。细节见 [编码规范](docs/FORMAT.md) 和 [读写对照实验](docs/SPATIAL-BENCHMARK.md)。

## Rust 转换

| 数据入口 | 用法 |
|---|---|
| WKB/EWKB 二进制与 Hex | 编解码、选择大小端、读取单要素并保留源 SRID |
| WKB/EWKB NDJSON | 批量要素、属性、ID、NULL 几何和完整上下文头 |
| GeoJSON | 读取 Geometry、Feature、FeatureCollection，混合类型自动分层，按 Chunk 输出 FeatureCollection |
| GeoJSON NDJSON | 逐行读入，经磁盘缓存统计 Schema 后分块编码 |
| TopoJSON | 导入命名对象、Transform 与 Arc 方向引用，按原始精度导出绝对坐标 |
| PostGIS | 只读快照导出表、视图和 SELECT 查询，使用游标批量读取、类型解析、磁盘缓存与分块写出 |

```sh
./target/release/topobuf encode examples/point.ewkb.hex out/point.topobuf --from ewkb-hex
./target/release/topobuf decode out/point.topobuf out/point.ewkb --to ewkb
./target/release/topobuf encode input.wkb out/data.topobuf --srid 4326 --epsg 4326
./target/release/topobuf decode out/data.topobuf out/data.ndjson --to ewkb-ndjson
./target/release/topobuf encode examples/xyz.topojson out/xyz.topobuf --epsg 4326
```

在 WKB/EWKB 转换中，`--srid` 用于补充或校验源数据库标识，写入 `source_srid`。`--epsg` 用于指定权威坐标参考定义，不会改动坐标值。PostGIS 导出时会查询 `spatial_ref_sys`，分别记录源标识和权威定义。还原 EWKB 时优先写回源 SRID。

生产数据库连接使用 TLS 校验证书和主机名。运行下面命令前，请在环境变量中设置 `TOPOBUF_DATABASE_URL`。

```sh
./target/release/topobuf postgis out/parcels.topobuf \
  --schema public --table parcels --geometry geom --id gid \
  --layer parcels --geometry-type polygon
./target/release/topobuf postgis out/query.topobuf --sql-file examples/postgis.sql
```

```rust
use topobuf::{wkb, EncodeOptions, Limits};

fn main() -> anyhow::Result<()> {
    let ewkb = hex::decode("0101000020e6100000000000000000f03f0000000000000040")?;
    let bytes = wkb::to_topobuf(&ewkb, None, &EncodeOptions::default())?;
    let dataset = topobuf::decode(&bytes, &Limits::default())?;
    assert_eq!(dataset.source_srid, Some(4326));
    assert_eq!(dataset.srid, None); // 权威定义由调用方或源数据库字典提供
    Ok(())
}
```

服务端可直接返回编码后的字节流。带属性的批量数据使用 `Feature`、`Dataset` 或 `Spool::push_wkb`，流式输出使用 `Reader::for_each_feature`。NDJSON 首行的 `TopoBufContext` v1 保存数据集上下文，后面每行对应一个要素。

## 浏览器 TypeScript 与 WASM

`@topobuf/js` 负责数据源与列式读取，`@topobuf/worker` 提供可取消的有界 Worker 后端。接口返回 JS 独立拥有的 `Float64Array`、`BigInt64Array`、`Uint32Array` 等缓冲区，释放 WASM 或内存扩容后，已返回的数组依然有效。

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

开发页位于 `http://127.0.0.1:5198/examples/browser-demo/`，支持 URL、本地文件、内置样例和图层切换。首次安装 `wasm32` target 和对应版本 `wasm-bindgen` CLI 的步骤见 [浏览器接口](docs/BROWSER.md)。

```ts
import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';

const pool = new TopoBufWorkerPool({ size: 2 });
try {
  const dataset = await TopoBufDataset.open('/data/parcels.topobuf', { backend: pool });
  try {
    for await (const chunk of dataset.readChunks({ bbox: [116, 39, 117, 40] })) {
      console.log(chunk.arcs.coordinates, chunk.layers);
    }
  } finally {
    dataset.close();
  }
} finally {
  pool.close();
}
```

HTTP Range 请求携带强 ETag 和 `If-Range`，确保多次请求读到同一文件版本。传入 `readChunks({ bbox })` 后，SDK 会通过内存索引筛选相交块，返回块内全部要素。缓存、并发读取、队列和解码各自设有上限，主线程与 Worker 返回相同的列式结构。

## 0.2.2 真实数据基准

下面是在本地 building 和 LUCC 数据集上对比 GeoJSON、TopoJSON、FlatGeobuf、GeoArrow 和 TopoBuf 的关键结果：

| 实测项目 | building | LUCC |
|---|---:|---:|
| 要素与坐标位置 | 251,014 / 1,534,849 | 9,384 / 4,345,620 |
| 坐标维度 | XYZ | XY |
| TopoBuf 原始编码文件 | 38.78 MiB | 64.08 MiB |
| TopoBuf Brotli 文件 | 15.61 MiB | 40.35 MiB |
| TopoBuf 原始编码，浏览器完整还原 | 140.3 ms | 147.0 ms |
| GeoArrow 原始编码，浏览器完整还原 | 62.3 ms | 70.5 ms |
| 重复使用的 Arc | 0 | 26,175 |

读取耗时从内存字节开始计时，到全部几何和属性对象就绪为止，预热 2 次后测量 7 次取中位数。两份数据中，GeoArrow 的完整还原速度最快，TopoBuf 的原始编码文件最小。统一做整文件 gzip-6 后，building 上最小的是 GeoArrow，LUCC 上最小的是严格保序的 TopoJSON。

对 LUCC 的字节分解显示，TopoBuf 中坐标占 **97.65%**，属性、位图和字典合计 **0.4039 MiB**。完整数据和测试条件见 [基准总览](docs/BENCHMARKS.md)、[building 报告](docs/benchmarks/BUILDING-2026-09-28.md) 和 [LUCC 报告](docs/benchmarks/LUCC-2026-09-28.md)。

## 文档与复现

[文档目录](docs/README.md) · [格式规范](docs/FORMAT.md) · [能力说明](docs/IMPLEMENTATION_STATUS.md) · [转换接入](docs/CONVERSIONS.md) · [浏览器接口](docs/BROWSER.md) · [架构与资源管理](docs/ARCHITECTURE.md) · [验证总览](docs/VERIFICATION.md) · [版本变更](CHANGELOG.md)

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
```

协议字段以 [`crates/topobuf/proto/topobuf.proto`](crates/topobuf/proto/topobuf.proto) 为准。本地包交付、运行参数、数据库集成测试和数据集基准复现步骤见 [测试说明](docs/TESTING.md)。
