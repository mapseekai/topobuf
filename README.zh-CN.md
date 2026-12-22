# TopoBuf

[English](README.md) · [本地预览包](docs/PREVIEW.zh-CN.md) · [Apache-2.0 许可证](LICENSE)

TopoBuf 0.3.0-alpha.1 是面向空间数据传输的二进制拓扑格式。它以原始 Float64 位模式保存坐标，提供共享 Arc、列式属性、独立 Chunk、尾部索引、Rust 转换工具，以及浏览器 TypeScript/WASM 读取接口。文件格式版本为 wire 0.2。

这是本地技术预览版。接口和可选压缩方式仍可能变化，请保留源数据。

## 核心能力

| 能力 | 说明 |
|---|---|
| 坐标保真 | 有限 XY/XYZ 的 Float64 位模式逐位保持，保留正负零、重复顶点、环起点和方向 |
| 几何表达 | Point、MultiPoint、LineString、MultiLineString、Polygon、MultiPolygon；区分 NULL 与 EMPTY |
| 共享拓扑 | Chunk 内共享位模式一致的 Arc，通过方向引用恢复原始有序坐标 |
| 数据上下文 | 保留显式 Schema、元数据、图层顺序、空图层、EPSG/WKT 与源 SRID |
| 属性列 | 标量属性、字符串字典、存在性与 NULL 位图、64 位 ID 和整数 |
| 文件组织 | 独立 Chunk、NONE、Gzip、Brotli、Zstd、ShuffleZstd、CRC32C、尾部索引与局部读取 |
| 转换链路 | WKB/EWKB、GeoJSON、TopoJSON 双向转换；PostGIS 表、视图和查询导出 |
| 浏览器消费 | URL/File/Blob/ArrayBuffer/Uint8Array、HTTP Range、独立 TypedArray、有界 Worker |

## 快速开始

请使用 Rust 1.92 或更高版本。Debian 和 Ubuntu 需要安装 `build-essential`、`pkg-config` 和 `libssl-dev`。Rust 构建使用 C/C++ 工具链，PostGIS 适配器使用系统 TLS，Protobuf 编译器通过 `protoc-bin-vendored` 提供。

```sh
cargo build --release --locked --workspace
mkdir -p out
./target/release/topobuf encode examples/adjacent.geojson out/adjacent.topobuf
./target/release/topobuf inspect out/adjacent.topobuf --verify
./target/release/topobuf decode out/adjacent.topobuf out/adjacent.geojson
```

示例包含两个相邻多边形。校验结果应显示一个块、两个要素。

输出采用同目录临时文件和原子替换。默认保护已有目标文件，成功写出后形成完整成品；需要替换已有文件时显式传入 `--force`。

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

前两种模式会改变行号，请用显式 ID 追踪要素。三种模式都保留要素内的顶点顺序和全部坐标位。Rust 使用 `EncodeOptions.partition` 选择模式。`encode` 和 `postgis` 使用相同参数。NDJSON 和 PostGIS 使用同一份临时文件分批排序，按顺序回读各批记录并归并。请为临时文件留出磁盘空间。详见[千万行写入测试](docs/benchmarks/EXTERNAL.md)和[三种分块方式实测](docs/PARTITION-BENCHMARK.md)。

默认压缩方式为 Zstd。`auto-zstd` 逐块比较普通 Zstd 与坐标字节重排后的 Zstd（`shuffle-zstd`），保留较小的结果，代价是两次压缩。两者均保留全部坐标位，读取时应使用支持帧 codec 4 的新版读取器。

详见[编码规范](docs/FORMAT.md)与[读写对照实验](docs/SPATIAL-BENCHMARK.md)。

## Rust 转换

| 数据入口 | 使用方式 |
|---|---|
| WKB/EWKB 二进制与 Hex | 编码、解码、大小端选择、单要素读取及源 SRID 保留 |
| WKB/EWKB NDJSON | 批量要素、属性、ID、NULL 几何及完整上下文头 |
| GeoJSON | Geometry、Feature、FeatureCollection 输入；混合类型分层；逐块 FeatureCollection 输出 |
| GeoJSON NDJSON | 逐行输入，经磁盘缓存统计 Schema，再分块编码 |
| TopoJSON | 命名对象、Transform、Arc 方向导入；原始精度绝对坐标导出 |
| PostGIS | 只读快照、表/视图/SELECT、游标批量读取、类型解析、磁盘缓存和分块导出 |

```sh
./target/release/topobuf encode examples/point.ewkb.hex out/point.topobuf --from ewkb-hex
./target/release/topobuf decode out/point.topobuf out/point.ewkb --to ewkb
./target/release/topobuf encode input.wkb out/data.topobuf --srid 4326 --epsg 4326
./target/release/topobuf decode out/data.topobuf out/data.ndjson --to ewkb-ndjson
./target/release/topobuf encode examples/xyz.topojson out/xyz.topobuf --epsg 4326
```

`--srid` 在 WKB/EWKB 路线中补充或校验源数据库标识，保存到 `source_srid`；`--epsg` 设置明确的权威坐标参考定义。坐标沿用输入值。PostGIS 导出查询 `spatial_ref_sys`，分别保留源标识与权威定义；还原 EWKB 时优先写回源 SRID。

生产连接使用 TLS 验证证书和主机名。运行示例前，在环境中设置 `TOPOBUF_DATABASE_URL`。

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

服务器可以直接返回编码字节。携带属性的批量数据使用 `Feature`、`Dataset` 或 `Spool::push_wkb`；流式输出使用 `Reader::for_each_feature`。NDJSON 首行 `TopoBufContext` v1 保存数据集上下文，其后为要素记录。

## 浏览器 TypeScript / WASM

`@topobuf/js` 提供数据源与列式读取，`@topobuf/worker` 提供可取消的有界解码后端。返回值为 JS 独立拥有的 Float64Array、BigInt64Array、Uint32Array 等缓冲区；生命周期与 WASM 内存分离。

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

开发页面：`http://127.0.0.1:5198/examples/browser-demo/`。支持 URL、本地文件、内置样例与图层切换。首次准备 wasm32 target 与匹配 wasm-bindgen CLI 的步骤见 [浏览器接入](docs/BROWSER.md)。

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

HTTP Range 使用强 ETag 与 If-Range 保持跨请求版本一致。传入 `readChunks({ bbox })` 后，SDK 会通过内存索引筛选相交块，返回块内所有要素。缓存、并发读取、队列及解码分别具有资源预算，主线程与 Worker 两种后端均可消费相同列式结果。

## 0.2.2 真实数据基准

已使用本地 building 与 LUCC 数据对 GeoJSON、TopoJSON、FlatGeobuf、GeoArrow 和 TopoBuf 完成格式体积、读取、导出、峰值内存及保真对比。

| 实测项目 | building | LUCC |
|---|---:|---:|
| 要素 / 坐标位置 | 251,014 / 1,534,849 | 9,384 / 4,345,620 |
| 坐标维度 | XYZ | XY |
| TopoBuf 原始编码文件 | 38.78 MiB | 64.08 MiB |
| TopoBuf Brotli 文件 | 15.61 MiB | 40.35 MiB |
| TopoBuf 原始编码，浏览器完整还原 | 140.3 ms | 147.0 ms |
| GeoArrow 原始编码，浏览器完整还原 | 62.3 ms | 70.5 ms |
| 重复使用的 Arc | 0 | 26,175 |

读取时间对应已在内存的输入，经 2 次预热、7 次测量取中位数，以全部几何和属性对象就绪为终点。结果按数据集与访问目标解释：两份数据中 GeoArrow 完整还原最快，TopoBuf 原始编码文件体积最小；统一 gzip-6 后，building 的 GeoArrow 和 LUCC 的严格保真 TopoJSON 分别取得各自最小体积。

LUCC 的字节级分析显示，TopoBuf 中坐标占 **97.65%**，属性、位图与字典合计 **0.4039 MiB**。完整指标与测试条件见 [基准总览](docs/BENCHMARKS.md)、[building 报告](docs/benchmarks/BUILDING-2026-09-28.md) 和 [LUCC 报告](docs/benchmarks/LUCC-2026-09-28.md)。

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

协议单一来源为 [`crates/topobuf/proto/topobuf.proto`](crates/topobuf/proto/topobuf.proto)。本地包交付、运行参数、数据库集成测试及数据集基准复现步骤集中在 [测试说明](docs/TESTING.md)。
