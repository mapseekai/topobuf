# TopoBuf

[English](README.md) · [文档目录](docs/README.md) · [本地预览包](docs/PREVIEW.zh-CN.md) · [Apache-2.0](LICENSE)

TopoBuf 是一种面向空间数据传输的二进制拓扑格式（wire 0.2）。它按原始 `f64` 位模式逐位保存有限 XY/XYZ 坐标（含正负零、重复顶点、环起点与方向），支持块内共享 Arc、列式属性、独立 Chunk 压缩和尾部索引，并提供 Rust 工具链与浏览器 TypeScript/WASM 读取接口。

当前 `0.3.0-alpha.1` 是本地技术预览版，API 和可选压缩编码仍可能变化，请保留源数据。

## 快速开始

需要 Rust 1.92+ 与 C/C++ 工具链。Debian 或 Ubuntu 需先安装 `build-essential`、`pkg-config` 和 `libssl-dev`。

```sh
cargo build --release --locked --workspace
export PATH="$PWD/target/release:$PATH"
mkdir -p out
topobuf encode examples/adjacent.geojson out/adjacent.topobuf
topobuf inspect out/adjacent.topobuf --verify
topobuf decode out/adjacent.topobuf out/adjacent.geojson
```

也可以运行 `cargo install --locked --path crates/topobuf-cli` 直接安装到 `PATH`。输出先写入同目录临时文件再原子替换，覆盖已有文件需显式加 `--force`。完整转换格式（WKB/EWKB、NDJSON、GeoJSON、TopoJSON、PostGIS）和参数见 [转换与接入](docs/CONVERSIONS.md)。

## 分块与压缩

| 参数 | 说明 | 适用场景 |
|---|---|---|
| `--partition spatial`（默认） | 所有图层按 XY 包围盒中心联合 Morton 排序，块内可跨图层共享 Arc | 多图层共用边界 |
| `--partition layer` | 按图层分别空间排序（兼容 `--spatial-sort`） | 按图层读取 |
| `--partition sequential` | 按图层保留输入顺序 | 依赖原始行号 |
| `--compression auto-zstd` | 逐块比较 Zstd 与字节重排 `shuffle-zstd`（codec 4）并取较小者 | 追求更小体积（需新版读取器） |

默认压缩为 Zstd。前两种排序模式会改变行号，请用显式 ID 追踪要素。NDJSON 与 PostGIS 都在单临时文件内分批排序并归并。选型实测见 [千万行外部排序](docs/benchmarks/EXTERNAL.md)、[多图层分块对照](docs/benchmarks/PARTITION.md) 和 [空间排序与压缩对照](docs/benchmarks/SPATIAL.md)。

## SDK 快速入口

Rust 核心库位于 `crates/topobuf`，协议定义见 [`crates/topobuf/proto/topobuf.proto`](crates/topobuf/proto/topobuf.proto)。运行 `cargo run --locked -p topobuf --example wkb_convert` 可查看 EWKB 转换和 `source_srid`/`EPSG` 分离示例。

浏览器端 `@topobuf/js` 与 `@topobuf/worker` 返回 JS 独立拥有的 TypedArray，支持 HTTP Range 与 16 叉内存索引：

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

```ts
import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';

const pool = new TopoBufWorkerPool({ size: 2 });
try {
  const ds = await TopoBufDataset.open('/data/parcels.topobuf', { backend: pool });
  try {
    for await (const chunk of ds.readChunks({ bbox: [116, 39, 117, 40] })) {
      console.log(chunk.arcs.coordinates, chunk.layers);
    }
  } finally {
    ds.close();
  }
} finally {
  pool.close();
}
```

开发页位于 `http://127.0.0.1:5198/examples/browser-demo/`。完整 API、Range 服务端配置与资源限制见 [浏览器运行时](docs/BROWSER.md)。

## 基准速览（0.2.2 真实数据）

| 指标 | building（XYZ） | LUCC（XY） |
|---|---:|---:|
| 要素 / 坐标位置 | 251,014 / 1,534,849 | 9,384 / 4,345,620 |
| TopoBuf 未压缩 / Brotli | 38.78 MiB / 15.61 MiB | 64.08 MiB / 40.35 MiB |
| TopoBuf / GeoArrow 完整还原 | 140.3 ms / 62.3 ms | 147.0 ms / 70.5 ms |
| 重复使用的 Arc | 0 | 26,175 |

两份数据中 GeoArrow 完整还原最快，TopoBuf 未压缩体积最小。整文件 gzip-6 后，building 上 GeoArrow 最小，LUCC 上严格保序 TopoJSON 最小。全部数据与最新 `0.3.0-alpha.1` 实验见 [基准报告总览](docs/benchmarks/README.md)。

## 更多文档与测试

[文档目录](docs/README.md) · [格式规范](docs/FORMAT.md) · [转换与接入](docs/CONVERSIONS.md) · [架构与资源管理](docs/ARCHITECTURE.md) · [测试与复现](docs/TESTING.md) · [版本变更](CHANGELOG.md)

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```
