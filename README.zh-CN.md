# TopoBuf

[English](README.md) · [文档目录](docs/README.md) · [本地预览包](docs/PREVIEW.zh-CN.md) · [Apache-2.0](LICENSE)

TopoBuf 是一种面向空间数据传输的二进制拓扑格式（wire `0.2`）。它按原始 `f64` 位模式逐位保存有限 XY/XYZ 坐标（含正负零、重复顶点、环起点与方向），支持块内共享 Arc、列式属性、独立 Chunk 压缩和尾部索引，并提供 Rust 工具链与浏览器 TypeScript/WASM 读取接口。

当前 `0.3.0-alpha.1` 是本地技术预览版。API 与可选压缩编码仍可能变化，请保留源数据。

## 环境要求

- **Rust 1.92+**。
- **C 工具链**（原生平台用于 `zstd-sys` 编译内嵌的 `libzstd`）。
- **Linux 额外依赖**。Debian 或 Ubuntu 需安装 `build-essential`、`pkg-config` 和 `libssl-dev`，供 `topobuf-postgis` 的 `native-tls` 链接 OpenSSL。

`crates/topobuf/src/proto.rs` 已签入预生成的 Protobuf 绑定，日常构建不需要安装 `protoc`。

## 快速开始

在仓库根目录构建并验证示例数据。

```sh
cargo build --release --locked --workspace
export PATH="$PWD/target/release:$PATH"
mkdir -p out
topobuf encode examples/adjacent.geojson out/adjacent.topobuf
topobuf inspect out/adjacent.topobuf --verify
topobuf decode out/adjacent.topobuf out/adjacent.geojson
```

也可以运行 `cargo install --locked --path crates/topobuf-cli` 直接把 `topobuf` 安装到 `PATH`。输出先写入同目录临时文件再原子替换，覆盖已有文件需加 `--force`。完整格式支持与参数见 [转换与接入](docs/CONVERSIONS.md)。

## 分块与压缩

| 参数 | 行为 | 适用场景 |
| --- | --- | --- |
| `--partition spatial`（默认） | 所有图层按 XY 包围盒中心联合 Morton 排序，块内可跨图层共享 Arc | 多图层共用边界 |
| `--partition layer` | 按图层分别空间排序（兼容 `--spatial-sort`） | 按图层独立读取 |
| `--partition sequential` | 按图层保留输入顺序 | 依赖原始行号 |
| `--compression auto-zstd` | 逐块比较 Zstd 与 `shuffle-zstd`（codec `4`）并取较小者 | 追求更小体积（需新版读取器） |
| `--compression shuffle-zstd` | 强制写入字节重排 Zstd（codec `4`） | 坐标字节高度相关 |

默认压缩为 Zstd。需要兼容 `0.2.2` 读取器时请不要启用 codec `4`。两种空间排序模式都会改变行号，请用显式 ID 追踪要素。NDJSON 与 PostGIS 导出在单个临时文件内分批排序并归并。实测对比见 [基准报告总览](docs/benchmarks/README.md)。

## SDK 入口

- **Rust 核心库**。位于 `crates/topobuf`，协议定义位于 [topobuf.proto](crates/topobuf/proto/topobuf.proto)。运行 `cargo run --locked -p topobuf --example wkb_convert` 查看 EWKB 转换与 `source_srid`/`EPSG` 分离行为。
- **浏览器运行时**。`@topobuf/js` 与 `@topobuf/worker` 通过 HTTP Range 按需拉取分块，返回 JS 独立拥有的 TypedArray 并自带 16 叉内存索引。详见 [浏览器运行时](docs/BROWSER.md)。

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

## 基准速览（0.2.2 真实数据）

| 指标 | building（XYZ） | LUCC（XY） |
| --- | ---: | ---: |
| 要素 / 坐标位置 | 251,014 / 1,534,849 | 9,384 / 4,345,620 |
| TopoBuf 未压缩 / Brotli | 38.78 MiB / 15.61 MiB | 64.08 MiB / 40.35 MiB |
| TopoBuf / GeoArrow 完整还原 | 140.3 ms / 62.3 ms | 147.0 ms / 70.5 ms |
| 重复使用的 Arc | 0 | 26,175 |

全部数据与 `0.3.0-alpha.1` 实验见 [基准报告总览](docs/benchmarks/README.md)。

## 验证与更多文档

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

完整文档导航见 [文档目录](docs/README.md)，版本变化见 [更新日志](CHANGELOG.md)。
