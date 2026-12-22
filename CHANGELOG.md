# 更新日志

所有版本变更按 Keep a Changelog 约定记录。版本号遵循 SemVer，当前 `0.3.0-alpha.1` 为本地预览版，文件头 wire 版本仍为 `0.2`。

## 0.3.0-alpha.1（本地预览）

### 破坏性变更（Rust API）

- `topobuf` 与 `topobuf-postgis` 不再对外暴露 `anyhow::Error`，改为各自导出的 `Error` 结构体与 `Result<T>` 别名，并提供 `is_*()` 错误分类方法。仅 `topobuf-cli` 保留 `anyhow`。
- `topobuf` 公开模块从 16 个收窄为 8 个（`codec`、`columnar`、`geojson`、`proto`、`spool`、`topojson`、`transport`、`wkb`），其余改为内部模块并移除 `pub use model::*`，统一在根部按名导出。
- 用强类型枚举替代裸整数和布尔参数。引入 `Dimensions`、`GeometryKind`、`IdKind`（保持整数 JSON 线格式兼容与反序列化校验），`geojson::to_value` 改用 `CrsOutput`，删除 `kind_name` 与 CLI 里的 `parse_kind`。
- 私有化 `SpatialReference` 字段并提供 `SpatialReference::new()` 与 getter，反序列化时自动校验不变量。
- 为 `Compression`、`Partition`、`FeatureId` 与 `topobuf_postgis::Source` 添加 `#[non_exhaustive]`。
- `Spool::new` 参数收拢为 `SpoolOptions`。`EncodeOptions` 新增必填字段 `partition`，完整结构体字面量必须显式填写。
- 帧压缩编号新增 `4`（`shuffle-zstd`）。旧版 `0.2.2` 读取器无法读取 codec `4` 帧，需要兼容旧读取器时请保留默认 Zstd。

### 新增

- 默认改为跨图层联合 Morton 空间分块（`--partition spatial`）。逐层空间排序用 `--partition layer`（兼容旧参数 `--spatial-sort`），保留输入顺序用 `--partition sequential`。
- NDJSON 与 PostGIS 流式导出改为在单个临时文件内按 8 MiB 窗口分桶排序并归并，不再在内存维护全量行索引。
- Rust 与浏览器端新增按需构建的 16 叉内存 Chunk 索引 `PackedTree`，用于视口包围盒粗筛。
- 新增 `shuffle-zstd` 与逐块比较取小的 `auto-zstd` 压缩选项。
- 根 `Cargo.toml` 升级为 `edition = "2024"` 与 `resolver = "3"`，纳入 `topobuf-postgis` 依赖声明，新增 `[workspace.lints]` 与 `clippy.toml`。
- 三个库 crate 启用 `#![warn(missing_docs)]` 并补齐公开项文档与根部可运行 doctest。

### 变更

- 将 `prost-build` 生成的绑定签入 `crates/topobuf/src/proto.rs`，删除 `crates/topobuf/build.rs` 与 `[build-dependencies]`，日常构建不再调用 `protoc`。协议定义保留在 `crates/topobuf/proto/topobuf.proto`。
- 将原 966 行的 `container.rs` 拆分为 `container/mod.rs`、`container/compression.rs`、`container/writer.rs` 和 `container/reader.rs`。
- `Writer<W>`、`Reader<R>` 定义上移除多余 trait bound，`Spool<S: Write>` 仅保留 `BufWriter` 所需的 `Write` 约束。补齐全部公开类型的 `Debug` 实现。
- `topobuf_postgis::ExportOptions` 补充 `Debug`、`table()` 构造器与链式 setter。`catalog::describe` 参数由 `&Option<String>` 改为 `Option<&str>`。
- `ArcBuilder::intern` 复用 `scratch` 缓冲区避免查重时无条件堆分配，WKB Multi 几何解码仅分配目标单个 `Vec` 并 `try_reserve_exact`。
- 提取 `MAX_ARC_ID`、`MAX_COMPRESSED_OVERHEAD`、`MAX_FRAME_OVERHEAD` 与 WKB 标志位常量，`Geometry::visit` 改为 `for` 循环。
- 项目采用 Apache-2.0 许可证，新增本地打包校验脚本与仅保留产物的预览工作流（不自动发布）。

### 修复

- 清除全部 18 处生产代码 `.unwrap()` 与非测试源码中的 glob 导入（仅保留 `wasm_bindgen::prelude::*`）。
- 将 `container/compression.rs` 中的 `Cursor` 移入 `#[cfg(not(target_arch = "wasm32"))]` 分支，消除 `wasm32` 目标下的未使用导入警告。

### 文档

- 精简重构文档目录，移除过时的阶段验证日志与重复报告，统一按使用、协议、基准和测试四类组织。
- 修正构建工具链说明（不再要求 `protoc`），并将 CLI 文档改为直接调用 `topobuf`。

## 0.2.2（浏览器 TS/WASM）

### 新增

- 新增 `topobuf-wasm`、`@topobuf/js` 和 `@topobuf/worker`，沿用 wire `0.2`。
- 输出 JS 独立拥有的 TypedArray，完整保留有限 Float64 坐标、BigInt ID 与属性、NULL/EMPTY 状态和目录信息。
- 支持非展开式列校验、HTTP Range 与 ETag 版本检查、有界缓存、并发与队列限制、任务取消及 Worker 重建。
- WASM 支持 NONE、Gzip、Brotli 和 Zstd 解码，补充三浏览器内核测试与 Canvas 演示页。

## 0.2.1（数据保真、CRS 来源与增量导出）

### 新增

- `Crs` 新增 `source_srid`、`authority` 和 `authority_code`，分开保存源数据库标识与权威 EPSG。独立 EWKB 的来源标识写入 `source_srid`，权威 EPSG 通过 `--epsg` 指定。
- NDJSON 输出首行新增 `TopoBufContext` v1（输入仍兼容无头记录）。
- 支持逐 Chunk 输出 GeoJSON 和 NDJSON、按行读取单要素和回调取消。
- PostGIS 递归解析嵌套 `NUMERIC` Domain 并支持明确类型的空表。

### 变更

- 高层 `Dataset` 保留显式 Schema 与 Metadata，时间戳、Float32 与全 NULL 列保持原始定义。
- 统一计算 Point 与 Arc 预算，超预算时自动二分拆批。

## 0.2.0（强制无损坐标）

### 破坏性变更

- 用 `FLOAT64_BITS`（packed `fixed64`）替代量化的 `sint32`，移除 Transform 以及 `scale`、`grid-size` 参数。
- 升级为容器 `0.2` 与 `topobuf.v2` schema，保留旧字段编号避免复用。`0.1` 文件需要从源数据重新导出。

### 变更

- 坐标通过 `to_bits`/`from_bits` 读写，保留有限 XY/XYZ、正负零、重复顶点和原始路径顺序，索引 bbox 改为源 CRS 下的 double。

## 0.1.0（首个参考实现）

### 新增

- 实现 Rust workspace、Protobuf schema、四种独立 Chunk 压缩、CRC32C、尾部索引、WKB/EWKB 与 GeoJSON/TopoJSON 转换、PostGIS 只读游标导出、CLI 和测试套件。
- 强制校验 Metadata、Chunk、Index 三处 CRC32C（结果 0 也视为有效值），offset 末尾值设为必须存在。
- 引入全局 `LayerSchema`、`layer_id` 和 `row_start`，防止跨块字段类型漂移与隐式 ID 冲突。
- 用 `geometry_validity` 位图区分 NULL 与 EMPTY，用 `presence` 位图区分属性键缺失与显式 NULL。
- 支持有符号 int64 ID、字符串与解压预算、原子文件输出，仅对已有顶点做精确路径共享。
