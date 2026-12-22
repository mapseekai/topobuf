# Changelog

## 0.3.0-alpha.1 (local preview)

- Default to joint Morton partitioning across layers. Use `--partition sequential` for the previous per-layer input order or `--partition layer` for independent spatial sorting. Rust callers with exhaustive `EncodeOptions` literals must supply `partition`.
- Sort NDJSON and PostGIS records in bounded batches and merge them from one temporary file.
- Add a lazy chunk index for Rust and browser queries.
- Add `shuffle-zstd` and `auto-zstd`. Codec 4 requires the new reader. The default remains Zstd on wire 0.2.
- Ship the schema inside the Rust core crate. Use `crates/topobuf/proto/topobuf.proto` in build tools.
- Use Apache-2.0. Add local package checks and a build workflow without publishing.

NDJSON 和 PostGIS 使用单个临时文件分批排序和归并。默认跨图层联合空间分块。依赖原始图层内行号时使用 `--partition sequential`，逐层空间排序使用 `--partition layer`。Rust 完整结构体字面量需补充 `EncodeOptions.partition`。预览版还提供内存分层索引和无损坐标字节重排。旧版读取器无法读取压缩编号 4。协议文件已移到核心 crate 目录。

## 文档更新 — 2026-09-28

- 新增 building / LUCC 真实数据基准总览、内部空间占用与机器可读证据。
- README、能力说明、转换、浏览器、格式与验证文档按能力和使用条件组织。
- 当前文档通过统一目录关联功能回归、独立协议验证及真实数据报告。

## 0.2.2 — browser TS/WASM

- 新增 topobuf-wasm、@topobuf/js、@topobuf/worker，沿用 wire 0.2。
- 输出独立 TypedArray；有限 Float64 坐标、BigInt ID/属性、NULL/EMPTY 和完整目录保留。
- 非展开式列校验、HTTP Range/ETag、一致性检查、有界缓存/并发/队列、取消及 Worker 重启。
- WASM 支持 NONE/Gzip/Brotli/Zstd 解码；增加三个浏览器内核的测试与 Canvas 演示。
- 现有 Rust 库和 CLI 回归继续保留，包通过 workspace 与本地安装包交付。

## 0.2.1 — 数据保真、CRS 来源与增量导出

- 高层 Dataset 保留显式 Schema 和 Metadata；时间戳、Float32、全 NULL 列保持原始定义。
- GeoJSON、TopoJSON 和 NDJSON 共享完整上下文，保留 WKT、空 XYZ、名称和图层顺序。
- 数值属性转换增加精度校验；PostGIS 递归解析 Numeric Domain，支持明确类型的空表与全 NULL 表。
- Crs 增加 source_srid / authority / authority_code，wire 保持 0.2；源数据库标识与权威 EPSG 分别表达。
- 接入变更：Dataset 新增字段；独立 EWKB 来源标识在 source_srid，--epsg 用于明确赋予 EPSG。
- 接入变更：NDJSON 输出首行是 TopoBufContext v1，输入仍兼容无头记录。
- Point+Arc 统一预算；写出前验证展开成本，BudgetExceeded 可自适应拆批。
- 逐 Chunk GeoJSON/NDJSON 输出、按行单要素读取、回调取消；WKB 多部件借用写出减少克隆。
- 增加保真、预算、流式 CLI、Numeric Domain 和自定义 SRID 回归；坐标继续保持 64 位无损契约。

## 0.2.0 — mandatory lossless coordinates

- BREAKING：FLOAT64_BITS packed fixed64替代量化sint32；移除Transform和scale/grid-size。
- 坐标使用to_bits/from_bits，保留有限XY/XYZ、signed zero、重复顶点与原始路径顺序。
- 拓扑键采用原始坐标位模式精确匹配；索引bbox改为源CRS的double。
- TopoJSON 输出绝对浮点坐标，WKB/EWKB 与磁盘 Spool 通过二进制几何转换。
- 容器版本0.2与topobuf.v2 schema，保留旧字段编号防止复用；0.1文件须从源重导。
- 增加逐位往返、1 ULP、随机位模式、重复节点、极值、压缩与畸形输入测试。

## 0.1.0 — 首个参考实现

实现 Rust workspace、Protobuf schema、四种独立 Chunk 压缩、CRC32C、尾索引、WKB/EWKB 与 GeoJSON/TopoJSON 转换、PostGIS 只读游标导出、CLI 和测试。

### 相对早期设计草案的修正

1. Header offset12 用作 Metadata CRC；三类 CRC 全部必选，结果 0 按有效校验值处理；0.1 flags=1。
2. 新增全局 LayerSchema、layer_id、row_start，避免不同 Chunk 的字段类型漂移和隐式 ID 冲突。
3. Geometry validity 区分 NULL 与 EMPTY；属性 presence 区分不存在与显式 NULL。
4. Delta 溢出单独检查；offset 末尾值从 SHOULD 改为 MUST。
5. 标准 GeoJSON 按 EPSG:4326 解释，其他数据使用明确 EPSG/WKT 或未知 CRS；原始坐标保持输入值。
6. Arc 构建在已有顶点上执行精确路径共享，几何表示与业务网络关系分别建模。
7. TopoJSON 的 XY Delta/Transform 与额外 Z 绝对值分开处理。
8. 增加 signed int64 ID、字符串展开预算、解压预算、未知特征拒绝和原子输出。
9. 建立独立 Chunk 与文件索引，作为局部读取及后续消费接口的基础。

这是首次落地的 wire 定义。改变核心解释方式的格式修订使用新的版本号，并配套迁移测试。
