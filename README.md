# topobuf

TopoBuf v0.2.2 是本项目定义的二进制拓扑空间数据传输格式。Rust 实现提供共享 Arc、原始Float64位级无损存储、列式属性、独立 Chunk、尾部索引，以及 WKB/EWKB、GeoJSON、TopoJSON 和 PostGIS 转换。

**当前是经过测试的首个参考实现，不是已发布的行业标准。** 所有源代码均在当前仓库内；尚未发布 crates.io/NPM 包。精度、几何类型和内存限制请先阅读下面的边界说明。

## 快速开始

本项目验证环境为 macOS Apple Silicon、Rust 1.92。需要 C/C++ 编译工具链；PostGIS 适配器使用系统 TLS。Protobuf 编译器通过 `protoc-bin-vendored` 提供，不要求全局安装 protoc。

```sh
cargo build --release --workspace
./target/release/topobuf --help
./target/release/topobuf encode examples/adjacent.geojson out/adjacent.topobuf
./target/release/topobuf inspect out/adjacent.topobuf --verify
./target/release/topobuf decode out/adjacent.topobuf out/adjacent.geojson
```

输出默认禁止覆盖；确认需要替换时传入 `--force`。写入采用同目录临时文件和原子替换，编码失败不会替换原有目标文件。

## 浏览器 TS / WASM

`@topobuf/js` 和 `@topobuf/worker` 提供 URL Range / 本地 Blob 读取、WASM 四种压缩解码、ChunkView、BigInt 列、压缩帧 LRU、有界 Worker 和取消重建。坐标仍为原始 Float64；返回独立 TypedArray，不借用 WASM 指针，不展开整批 Feature 对象。

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm fixtures
pnpm demo
```

开发页面：`http://127.0.0.1:5198/examples/browser-demo/`。支持地址、本地文件、内置样例和图层切换。首次准备 wasm32 target 与匹配 wasm-bindgen CLI 的步骤见 [浏览器接入](docs/BROWSER.md)。包目前在 workspace 使用，尚未发布 npm。

```ts
import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';
const pool = new TopoBufWorkerPool({ size: 2 });
try {
  const ds = await TopoBufDataset.open('/data/parcels.topobuf', { backend: pool });
  try {
    for await (const chunk of ds.readChunks()) {
      console.log(chunk.arcs.coordinates, chunk.layers);
    }
  } finally { ds.close(); }
} finally { pool.close(); }
```

URL Range 默认要求强 ETag；分段请求发生版本变化时拒绝混合数据。初次200响应可在预算内全量回退。详细部署、所有权和限制见 [BROWSER.md](docs/BROWSER.md)，实测见 [浏览器验证](docs/BROWSER-VERIFICATION.md)。

## 已实现的转换

| 输入 | TopoBuf 编码 | 从 TopoBuf 输出 |
|---|---|---|
| WKB 二进制 / Hex | 支持，XY / ISO XYZ | 支持，单要素选择和字节序控制 |
| EWKB 二进制 / Hex | 支持，XY / XYZ、SRID | 支持，SRID 写回 EWKB |
| WKB/EWKB NDJSON | 支持，多要素、属性、ID、NULL | 支持，保留图层和类型信息 |
| GeoJSON | 支持六类几何和混合类型自动分层 | 支持 FeatureCollection |
| GeoJSON NDJSON | 支持逐行输入 | 当前用 GeoJSON 或 WKB NDJSON 输出 |
| TopoJSON | 支持命名对象、Arc 方向和 Transform | 支持重新构建全局 Topology |
| PostGIS 表 / 视图 / SELECT | 支持只读游标、磁盘缓存、分块编码 | 数据库回写不在当前实现范围内 |

### WKB / EWKB

```sh
./target/release/topobuf encode examples/point.ewkb.hex out/point.topobuf --from ewkb-hex
./target/release/topobuf decode out/point.topobuf out/point.ewkb --to ewkb
./target/release/topobuf decode out/point.topobuf out/point.wkb --to wkb --big-endian
./target/release/topobuf encode input.wkb out/input.topobuf --srid 4326
./target/release/topobuf encode examples/records.ndjson out/records.topobuf --from ewkb-ndjson --chunk-features 1
```

对于 WKB/EWKB，`--srid` 是源数据库标识的补充/校验，保存到 `source_srid`；不会自动当作 EPSG。明确知道坐标系时使用 `--epsg 4326` 等赋予权威定义。两者都不进行重投影。PostGIS 导出会查询 `spatial_ref_sys` 区分源标识与权威坐标系。多个独立 WKB 不能不加边界地拼接；批量输入请使用 NDJSON 或 Rust `Spool` API。

### TopoJSON

```sh
./target/release/topobuf encode examples/xyz.topojson out/xyz.topobuf --srid 4326
./target/release/topobuf decode out/xyz.topobuf out/xyz.topojson --to topojson
```

### PostGIS

生产连接默认要求经过证书验证的 TLS。使用环境变量，避免把密码写入命令历史或仓库：

```sh
export TOPOBUF_DATABASE_URL='postgresql://user:password@host/database'
./target/release/topobuf postgis out/parcels.topobuf \
  --schema public --table parcels --geometry geom --id gid \
  --layer parcels --geometry-type polygon
```

坐标按原始CRS的Float64位模式保存；无需设置scale、grid-size或小数位数。这些有损控制已从API和CLI移除。

```sh
./target/release/topobuf postgis out/query.topobuf --sql-file examples/postgis.sql --geometry-type polygon
```

仅本机隔离测试或明确接受明文连接的环境使用 `--allow-plaintext`。实际连接协议和安全边界见 [转换说明](docs/CONVERSIONS.md)。

## Rust API

核心 crate 在 `crates/topobuf`，完整示例见 `crates/topobuf/examples/wkb_convert.rs`。

```rust
use topobuf::{wkb, EncodeOptions, Limits};
fn main() -> anyhow::Result<()> {
let ewkb = hex::decode("0101000020e6100000000000000000f03f0000000000000040")?;
let bytes = wkb::to_topobuf(&ewkb, None, &EncodeOptions::default())?;
let dataset = topobuf::decode(&bytes, &Limits::default())?;
assert_eq!(dataset.source_srid, Some(4326));
assert_eq!(dataset.srid, None); // 独立 EWKB 的数据库标识不自动等同 EPSG
    Ok(())
}
```

服务端可以直接返回 `bytes`，无须中间 GeoJSON。携带属性的批量导出使用 `Feature` / `Dataset` 或 `Spool::push_wkb`。

## 0.2.1 数据保真与增量导出

`Dataset` 现在保留显式字段 Schema、自定义 Metadata 与完整 `SpatialReference`。已有文件解码后重编码不会重新猜测时间戳、Float32 或全 NULL 字段类型。修改字段结构时应同时修改 Schema；仅对需要重新推断的图层删除 `schemas` 项，再调用 `resolve_schemas()`。

GeoJSON / TopoJSON 使用 `topobuf:reference`、`topobuf:schemas`、`topobuf:metadata` 等扩展保存空图层、XYZ、数据集名称和图层顺序。WKB/EWKB NDJSON 输出第一行是 `TopoBufContext` v1 上下文头，后续才是要素记录；旧的逐行消费者需要识别此头。无头 NDJSON 输入仍支持全局推断。

```sh
./target/release/topobuf encode input.ewkb out/data.topobuf --epsg 4326
./target/release/topobuf decode out/data.topobuf out/data.ndjson --to ewkb-ndjson
./target/release/topobuf decode out/data.topobuf out/one.ewkb --to ewkb --feature-index 10
./target/release/topobuf decode out/data.topobuf out/data.geojson --max-decoded-bytes 67108864
```

GeoJSON、WKB/EWKB NDJSON 和单要素输出逐 Chunk 处理；TopoJSON 仍需物化选择集重建全局拓扑。`Writer::write_batch` 按编码/解码预算自适应拆批，单个要素过大则报错，不裁切几何。PostGIS 的输入仍使用两遍磁盘缓存，不是在线首批即发协议。

高精度 JSON 属性无法在支持的数值类型中安全表达时会明确报错，调用方可以显式传十进制字符串。数据库直接/嵌套 Domain 的 NUMERIC/MONEY 按字符串保留。详细范围及回归见 [本轮修复记录](docs/REPAIRS-0.2.1.md)。

## 重要边界

- **坐标强制位级无损**：每个受支持的有限XY/XYZ值写入原始64位浮点位模式，解码后`to_bits()`必须相等。保留正负零、重复顶点、环起点与方向；不量化、不舍入、不使用浮点Delta。
- 共享拓扑只合并已有位模式完全相同的顶点/路径；不会自动求交、补齐不同采样密度的共线边、吸附或修复无效几何。
- 支持 Point、MultiPoint、LineString、MultiLineString、Polygon、MultiPolygon；XY/XYZ。M/ZM、曲线、TIN、嵌套 GeometryCollection 明确拒绝。
- 不跨 Chunk 引用 Arc。一个 Chunk 可通过 Writer API 包含多个图层；便利函数 `write_dataset` 默认按图层逐块写入。
- Protobuf中坐标使用packed fixed64；prost解码仍会分配，**不等于零拷贝 TypedArray**。
- 已提供浏览器 TS/WASM 解码、HTTP Range 和 Worker 后端；空间 RTree、自动 noding 与地图专用 Source 尚未实现。
- `--bbox` 返回与范围相交的完整 Chunk 中的要素，属于粗筛，不是逐要素精确空间查询或裁切。

旧版0.1量化文件不能恢复已丢失精度，0.2 reader明确拒绝；请从原始WKB/EWKB/PostGIS重新导出。

## 文档与验证

- [格式规范](docs/FORMAT.md)：实际 wire format 与所有不变量。
- [转换说明](docs/CONVERSIONS.md)：WKB/EWKB/PostGIS、属性与 CRS 映射。
- [架构与安全](docs/ARCHITECTURE.md)：拓扑算法、磁盘缓存和预算。
- [测试说明](docs/TESTING.md)、[验证记录](docs/VERIFICATION.md)。
- [实现状态](docs/IMPLEMENTATION_STATUS.md)、[草案修订](CHANGELOG.md)。
- [`proto/topobuf.proto`](proto/topobuf.proto)：唯一 Protobuf schema，不维护手写的平行 Rust 定义。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
cargo run --release -p topobuf --example benchmark -- 64
```

尚未选择对外发布许可证；本仓库 `publish = false`，正式发布前需要补充授权和兼容性政策。

## 浏览器 TS/WASM

`@topobuf/js` 提供 URL/File/Blob 的列式读取，`@topobuf/worker` 提供可取消的有界解码后端。运行 `pnpm build:browser` 后用 `pnpm demo` 打开演示。详见 [浏览器接入](docs/BROWSER.md) 和 [独立验证记录](docs/BROWSER-CONTRACT-VERIFICATION.md)。
