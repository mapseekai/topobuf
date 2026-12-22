# TopoBuf 0.3.0-alpha.1 能力说明

本文列出 TopoBuf 0.3.0-alpha.1（wire 0.2）已实现的功能范围。仓库包含 Rust 核心库、CLI、PostGIS 适配器、浏览器 WASM 模块、TypeScript SDK 和 Worker 后端。

## 几何与坐标

支持 Point、MultiPoint、LineString、MultiLineString、Polygon、MultiPolygon 的 XY 与 XYZ 表达。所有有限坐标直接保存 Float64 原始位模式，逐位保留正负零、次正规数、相邻可表示值、连续重复顶点、环起点与方向。

支持 Point EMPTY、整体 MultiPoint EMPTY、空线、空面，以及 MultiLineString 和 MultiPolygon 中的 EMPTY 子项。几何有效性位图区分 NULL 与 EMPTY，类型和维度由数据集上下文定义。

## 拓扑与文件组织

每个 Chunk 独立维护字符串字典、Arc 表、层级 offsets 和压缩流，同一 Chunk 内的多个图层可共享完全相同的坐标路径。这种组织方式支持按块并行解码和局部读取。

文件依次包含 Metadata、连续的 Chunk frame、尾部索引和 Footer。编码与解码都支持 NONE、Gzip、Brotli、Zstd 和 ShuffleZstd 五种模式，Metadata、Chunk 和 Index 都带 CRC32C 校验。

## 数据语义

高层 `Dataset` 保留显式 Schema、自定义 Metadata、名称、图层顺序、空图层、维度和完整 `SpatialReference`。源数据库 SRID 与 EPSG、authority、WKT 分开存放，导出 EWKB 时优先写回源 SRID。

列式属性支持布尔、32/64 位整数、32/64 位浮点、字符串和毫秒时间戳。存在性位图区分属性键缺失，NULL 位图标记显式空值，字符串字典复用列名与字符串值。高精度业务数字可显式存为十进制字符串，数值转换会检查精度是否丢失。

## 转换与数据库导出

WKB/EWKB 支持二进制、Hex、大小端选择和批量 NDJSON。GeoJSON 支持单几何、Feature、FeatureCollection 和逐行 NDJSON。TopoJSON 支持命名对象、Transform 和方向引用导入，导出时写绝对坐标并保留原始精度。

PostGIS 适配器通过只读 `REPEATABLE READ` 快照和批量游标导出表、视图与 SELECT 查询。它解析 Domain 基础类型、geometry typmod、属性 Schema 和 `spatial_ref_sys`，也能保留明确类型的空表和全 NULL 表上下文。大批量输入经 `Spool` 落到临时磁盘，先统计全局信息再分块写出。

## 增量读取与资源管理

`Writer` 顺序写入输出，并可在超预算时二分拆批。`Reader` 支持 `Read + Seek` 定位、逐块读取、按行读单要素，以及可中断的回调遍历。GeoJSON 与 NDJSON 逐块写出，TopoJSON 则在完整选择集上重建全局拓扑。

库内分别限制输入字节、Protobuf 长度、存储坐标、拓扑展开坐标、字符串与属性展开量、Chunk 数量和磁盘缓存。CLI 使用原子替换保护已有文件，调用方还需要结合操作系统限额控制实际资源占用。

## 浏览器读取

TypeScript SDK 支持 URL、File、Blob、ArrayBuffer 和 Uint8Array。WASM 解码输出独立的 TypedArray，其中坐标为 `Float64Array`，64 位整数和 ID 为 BigInt 数组，字符串属性存字典索引。

HTTP Range 默认检查强 ETag 与 `If-Range`，核对响应长度与范围，并支持受限的 200 回退、取消和超时。压缩帧 LRU、并发读取上限和 Worker 队列一起限制在途资源。Worker 各自持有独立的 WASM 实例，用 Transferable 转移输出缓冲，并在取消或超时后重建实例。

`examples/browser-demo` 提供基于 Vite、TypeScript 和 Canvas 的演示页，支持加载 URL、本地文件与内置样例，也可切换图层和主线程/Worker 后端。

## 验证情况

本版测试与打包步骤见 [本地预览包](PREVIEW.zh-CN.md)。旧版测试记录和真实数据基准见 [验证总览](VERIFICATION.md) 和 [基准总览](BENCHMARKS.md)。
