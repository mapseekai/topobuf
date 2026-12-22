# Changelog

## 0.3.0-alpha.1（本地预览）

- 默认改为跨图层联合 Morton 空间分块。需要保留旧版逐层输入顺序时用 `--partition sequential`，需要逐层独立空间排序时用 `--partition layer`。Rust 调用方如果用完整结构体字面量构造 `EncodeOptions`，必须补上 `partition` 字段。
- NDJSON 和 PostGIS 改为在单个临时文件里分批排序并归并，不再在内存维护全量行索引。
- 新增按需构建的内存分层 Chunk 索引，供 Rust 和浏览器端的视口查询使用。
- 新增 `shuffle-zstd` 和 `auto-zstd`（帧 codec 4），默认压缩仍为 wire 0.2 上的 Zstd。读取 codec 4 帧需要新版读取器。
- 协议文件移到核心 crate 内部，构建脚本请改用 `crates/topobuf/proto/topobuf.proto`。
- 采用 Apache-2.0 许可证，并新增本地打包校验脚本与仅保留构建产物的 CI 工作流（不自动发布）。

English summary.

- Default to joint Morton partitioning across layers. Pass `--partition sequential` to keep the old per-layer input order, or `--partition layer` for independent per-layer spatial sorting. Rust callers with exhaustive `EncodeOptions` literals must now set `partition`.
- Sort NDJSON and PostGIS records in bounded batches and merge them from a single temporary file.
- Add a lazy in-memory chunk index for Rust and browser bounding-box queries.
- Add `shuffle-zstd` and `auto-zstd` (frame codec 4), while keeping plain Zstd on wire 0.2 as the default. Codec 4 frames require an updated reader.
- Move the Protobuf schema into the core crate at `crates/topobuf/proto/topobuf.proto`.
- License the project under Apache-2.0 and add local packaging checks plus a build-only preview workflow without publishing.

## 2026-09-28 文档更新

- 新增 building 和 LUCC 真实数据基准总览、字节级空间占用分析与机器可读结果。
- 整理 README、能力说明、转换、浏览器、格式和验证文档，统一导航并补充各测试批次的链接。

## 0.2.2（浏览器 TS/WASM）

- 新增 `topobuf-wasm`、`@topobuf/js` 和 `@topobuf/worker`，继续沿用 wire 0.2。
- 解码输出独立的 TypedArray，完整保留有限 Float64 坐标、BigInt ID 与属性、NULL/EMPTY 和目录信息。
- 实现非展开式列校验、HTTP Range/ETag 版本检查、有界缓存、并发与队列限制、任务取消及 Worker 重建。
- WASM 支持 NONE、Gzip、Brotli 和 Zstd 解码，补充三个浏览器内核的测试与 Canvas 演示页。
- 保留现有 Rust 库和 CLI 回归测试，TS 包可通过 workspace 或本地 tgz 安装包使用。

## 0.2.1（数据保真、CRS 来源与增量导出）

- 高层 `Dataset` 保留显式 Schema 和 Metadata，时间戳、Float32 与全 NULL 列保持原始定义。
- GeoJSON、TopoJSON 和 NDJSON 共享完整上下文，保留 WKT、空 XYZ、名称与图层顺序。
- 数值属性转换增加精度校验。PostGIS 递归解析 Numeric Domain，支持明确类型的空表与全 NULL 表。
- `Crs` 新增 `source_srid`、`authority` 和 `authority_code`，wire 版本保持 0.2，分开保存源数据库标识和权威 EPSG。
- **接入变化。** `Dataset` 新增字段。独立 EWKB 的来源标识写入 `source_srid`，权威 EPSG 需要通过 `--epsg` 显式指定。
- **接入变化。** NDJSON 输出首行变为 `TopoBufContext` v1，输入仍兼容无头记录。
- 统一计算 Point 与 Arc 的坐标预算。写出前检查展开成本，遇到 `BudgetExceeded` 可自适应拆批。
- 支持逐 Chunk 输出 GeoJSON 和 NDJSON、按行读取单要素和回调取消。WKB 多部件改为借用写出以减少克隆。
- 补充保真、预算、流式 CLI、Numeric Domain 和自定义 SRID 回归测试，坐标维持 64 位无损存储。

## 0.2.0（强制无损坐标）

- **破坏性变更。** 用 `FLOAT64_BITS`（packed fixed64）替代量化的 `sint32`，移除 Transform 以及 `scale`、`grid-size` 参数。
- 坐标通过 `to_bits`/`from_bits` 读写，保留有限 XY/XYZ、正负零、重复顶点和原始路径顺序。
- 拓扑判等直接比较原始坐标位模式，索引 bbox 改为源 CRS 下的 double。
- TopoJSON 导出绝对浮点坐标，WKB/EWKB 与磁盘 `Spool` 直接走二进制几何转换。
- 容器版本升级到 0.2（`topobuf.v2` schema），保留旧字段编号避免复用。0.1 文件需要从源数据重新导出。
- 补充逐位往返、1 ULP、随机位模式、重复节点、极值、压缩和畸形输入测试。

## 0.1.0（首个参考实现）

实现 Rust workspace、Protobuf schema、四种独立 Chunk 压缩、CRC32C、尾部索引、WKB/EWKB 与 GeoJSON/TopoJSON 转换、PostGIS 只读游标导出、CLI 和测试套件。

### 相对早期设计草案的修正

1. Header 偏移 12 存放 Metadata CRC。三处 CRC 全部必选，校验结果 0 也视为有效值，0.1 flags 固定为 1。
2. 新增全局 `LayerSchema`、`layer_id` 和 `row_start`，防止跨 Chunk 字段类型漂移与隐式 ID 冲突。
3. 几何 validity 位图区分 NULL 与 EMPTY，属性 presence 位图区分键缺失与显式 NULL。
4. 单独检查 Delta 溢出，并将 offset 末尾值要求从 SHOULD 改为 MUST。
5. 标准 GeoJSON 按 EPSG:4326 解释，其他数据使用明确 EPSG/WKT 或保持未知 CRS，坐标保留输入值。
6. Arc 构建只对已有顶点做精确路径共享，业务网络关系不由几何表示承担。
7. TopoJSON 分别处理 XY 的 Delta/Transform 和额外 Z 轴的绝对值。
8. 增加有符号 int64 ID、字符串与解压预算，拒绝未知特征，并使用原子文件输出。
9. 建立独立 Chunk 与文件索引，为局部读取和后续读取接口打下基础。

这是首次落地的 wire 定义。改变核心语义的格式调整必须升级版本号并配套迁移测试。
