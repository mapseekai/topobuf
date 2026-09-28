# TopoBuf 0.2.2 能力说明

格式版本：wire 0.2。实现由 Rust 核心库、CLI、PostGIS 适配器、浏览器 WASM、TypeScript SDK 和 Worker 后端组成。

## 几何与坐标

支持 Point、MultiPoint、LineString、MultiLineString、Polygon、MultiPolygon 的 XY/XYZ 表达。所有有限坐标使用原始 Float64 位模式保存；正负零、次正规数、相邻可表示值、连续重复顶点、环起点和方向逐位保持。

Point EMPTY、整体 MultiPoint EMPTY、空线、空面，以及 MultiLineString/MultiPolygon 中的 EMPTY 子项都有对应表示。几何有效性位图区分 NULL 与 EMPTY，类型与坐标维度由数据集上下文明确描述。

## 拓扑和文件组织

Chunk 内采用共享 Arc 表、层级 offsets 和方向引用。同一块内多个图层可共享完全相同的坐标路径。每个块具有独立字典、拓扑和压缩流，支持并行任务分配与局部读取。

容器提供 Metadata、顺序 Chunk frame、尾部索引及 Footer。NONE、Gzip、Brotli、Zstd 四种模式均具有编解码路径；Metadata、Chunk 和 Index 使用 CRC32C 检查完整性。

## 数据语义

显式字段 Schema、自定义 Metadata、名称、图层顺序、空图层、维度和完整 SpatialReference 随高层 Dataset 保留。源数据库 SRID 与 EPSG、authority、WKT 分别表达，EWKB 导出优先恢复源标识。

列式属性提供布尔、32/64 位整数、32/64 位浮点、字符串和毫秒时间戳。存在性位图与 NULL 位图分别恢复属性键和空值，字符串字典用于复用名称及取值。高精度业务量可显式采用十进制字符串，数值转换带精度检查。

## 转换与数据库导出

WKB/EWKB 支持二进制、Hex、大小端及批量 NDJSON。GeoJSON 提供单几何、Feature、FeatureCollection 和逐行输入；TopoJSON 提供命名对象、Transform、方向引用导入及保持原始精度的绝对坐标导出。

PostGIS 表、视图及 SELECT 通过只读 REPEATABLE READ 快照与批量游标导出。适配器解析 Domain 基础类型、geometry typmod、属性 Schema 与 spatial_ref_sys，完整保存明确类型的空表和全 NULL 表上下文。Spool 通过临时磁盘与全局统计组织大批量输入。

## 增量读取与资源管理

Writer 支持顺序 Write 输出及按解码成本自适应拆批。Reader 提供 Read+Seek 定位、逐块读取、按行单要素读取和可中断的要素回调。GeoJSON/NDJSON 逐块输出，TopoJSON 在完整选择集上构建全局拓扑。

资源管理分别检查输入字节、Protobuf 长度、存储坐标、拓扑展开坐标、字符串与属性展开量、Chunk 数量和磁盘缓存。原子输出保护已有文件，调用方通过资源预算与操作系统限额共同控制运行环境。

## 浏览器消费

TypeScript SDK 支持 URL、File、Blob、ArrayBuffer 和 Uint8Array。WASM 输出独立 TypedArray，坐标使用 Float64Array，64 位整数与 ID 使用 BigInt 数值列，字符串属性通过字典索引访问。

HTTP Range 提供强 ETag/If-Range 版本校验、长度与范围检查、受限 200 回退、取消和超时。压缩帧 LRU、有界读取并发及 Worker 队列控制在途资源。Worker 提供独立 WASM 实例、Transferable 输出，以及取消或超时后的实例重建。

Vite + TypeScript + Canvas 演示提供 URL、本地文件、样例和图层选择，支持主线程与 Worker 两种后端。

## 验证依据

功能回归覆盖 108 项 Rust 测试、独立 WKB/EWKB 字节往返、Schema/CRS 回归以及分阶段数据库测试。浏览器在 Chromium、Firefox、WebKit 中验证四种压缩、Buffer 所有权、网络协议、取消恢复和生产构建。

building 与 LUCC 真实数据基准同时记录文件体积、完整读取、导出时间、内存、保真指纹和 Arc 复用；LUCC 进一步提供逐字节空间分解。各执行批次与实测条件见 [验证总览](VERIFICATION.md) 和 [基准总览](BENCHMARKS.md)。
