# Changelog

## 0.3.0-alpha.1（本地预览）

- 默认改为跨图层联合 Morton 空间分块。保留旧版逐层输入顺序用 `--partition sequential`，逐层独立排序用 `--partition layer`。Rust 调用方使用完整 `EncodeOptions` 字面量时必须补上 `partition` 字段。
- NDJSON 和 PostGIS 改为在单个临时文件里分批排序并归并，不再在内存维护全量行索引。
- 新增按需构建的 16 叉内存 Chunk 索引，供 Rust 和浏览器端的视口查询使用。
- 新增 `shuffle-zstd` 和 `auto-zstd`（帧 codec 4），默认压缩仍为 wire 0.2 上的 Zstd。读取 codec 4 帧需要新版读取器。
- 协议文件移到 `crates/topobuf/proto/topobuf.proto`。
- 采用 Apache-2.0 许可证，新增本地打包校验脚本与仅保留构建产物的预览工作流（不自动发布）。

English summary.

- Default to joint Morton partitioning across layers. Pass `--partition sequential` for per-layer input order or `--partition layer` for independent per-layer spatial sorting. Exhaustive Rust `EncodeOptions` literals must set `partition`.
- Sort NDJSON and PostGIS records in bounded batches and merge them from a single temporary file.
- Add a lazy 16-way in-memory chunk index for Rust and browser bounding-box queries.
- Add `shuffle-zstd` and `auto-zstd` (frame codec 4), keeping Zstd on wire 0.2 as the default. Codec 4 frames require an updated reader.
- Move the Protobuf schema to `crates/topobuf/proto/topobuf.proto`.
- License the project under Apache-2.0 and add local packaging checks plus a build-only preview workflow.

## 0.2.2（浏览器 TS/WASM）

- 新增 `topobuf-wasm`、`@topobuf/js` 和 `@topobuf/worker`，沿用 wire 0.2。
- 输出独立 TypedArray，完整保留有限 Float64 坐标、BigInt ID 与属性、NULL/EMPTY 和目录信息。
- 实现非展开式列校验、HTTP Range/ETag 版本检查、有界缓存、并发与队列限制、任务取消及 Worker 重建。
- WASM 支持 NONE、Gzip、Brotli 和 Zstd 解码，补充三浏览器内核测试与 Canvas 演示页。

## 0.2.1（数据保真、CRS 来源与增量导出）

- 高层 `Dataset` 保留显式 Schema 和 Metadata，时间戳、Float32 与全 NULL 列保持原始定义。
- `Crs` 新增 `source_srid`、`authority` 和 `authority_code`，分开保存源数据库标识和权威 EPSG。独立 EWKB 的来源标识写入 `source_srid`，权威 EPSG 通过 `--epsg` 指定。
- NDJSON 输出首行新增 `TopoBufContext` v1（输入仍兼容无头记录），并统一计算 Point 与 Arc 预算，超预算时自动二分拆批。
- 支持逐 Chunk 输出 GeoJSON 和 NDJSON、按行读取单要素和回调取消。PostGIS 递归解析 Numeric Domain 并支持明确类型的空表。

## 0.2.0（强制无损坐标）

- **破坏性变更。** 用 `FLOAT64_BITS`（packed fixed64）替代量化的 `sint32`，移除 Transform 以及 `scale`、`grid-size` 参数。
- 坐标通过 `to_bits`/`from_bits` 读写，保留有限 XY/XYZ、正负零、重复顶点和原始路径顺序，索引 bbox 改为源 CRS 下的 double。
- 升级为容器 0.2 与 `topobuf.v2` schema，保留旧字段编号避免复用。0.1 文件需要从源数据重新导出。

## 0.1.0（首个参考实现）

实现 Rust workspace、Protobuf schema、四种独立 Chunk 压缩、CRC32C、尾部索引、WKB/EWKB 与 GeoJSON/TopoJSON 转换、PostGIS 只读游标导出、CLI 和测试套件。关键设计包括：

- 强制校验 Metadata、Chunk、Index 三处 CRC32C（结果 0 也视为有效值），offset 末尾值设为 MUST。
- 引入全局 `LayerSchema`、`layer_id` 和 `row_start`，防止跨块字段类型漂移与隐式 ID 冲突。
- 用 `geometry_validity` 位图区分 NULL 与 EMPTY，用 `presence` 位图区分属性键缺失与显式 NULL。
- 支持有符号 int64 ID、字符串与解压预算、原子文件输出，并只对已有顶点做精确路径共享。
