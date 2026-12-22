# 架构与资源管理

本文说明 TopoBuf `0.3.0-alpha.1` 的模块划分、编码与读取路径、拓扑规则及资源预算。二进制字段布局见 [格式规范](FORMAT.md)。

## 1. 模块职责

| 模块 | 职责 |
| --- | --- |
| `topobuf` | 公开 `codec`、`columnar`、`geojson`、`proto`、`spool`、`topojson`、`transport`、`wkb` 八个模块，并在根部导出核心类型、自有 `Error`、`EncodeOptions`、`Reader`、`Writer` 与 `sort_dataset` |
| `topobuf::container`（内部拆分） | 分为 `mod.rs`、`compression.rs`、`writer.rs` 与 `reader.rs`，分别负责顶层入口与选项、五种帧压缩、流式写出与可定位读取 |
| `topobuf-postgis` | 目录与 typmod 解析、TLS、只读快照游标与自有 `Error` |
| `topobuf-cli` | CLI 参数解析、格式路由、原子临时文件输出与增量导出 |
| `topobuf-wasm` | 浏览器端目录与 Chunk 解码、列式校验与独立 TypedArray 输出 |
| `@topobuf/js` | 输入源、HTTP Range、目录、16 叉内存索引（`src/spatial.ts`）、帧 LRU 与并发控制 |
| `@topobuf/worker` | 有界队列、独立 WASM 实例、超时/取消重建与 Transferable 输出 |

[`crates/topobuf/proto/topobuf.proto`](../crates/topobuf/proto/topobuf.proto) 是协议模型的唯一来源。对应的 `prost` 绑定已预先生成并签入 [`crates/topobuf/src/proto.rs`](../crates/topobuf/src/proto.rs)，日常构建不需要调用 `protoc`。核心 Rust 代码使用 safe Rust 并启用 `#![forbid(unsafe_code)]`。

## 2. 编码与排序路径

内存编码先构造并校验 `Dataset`，扫描全局包围盒与 Schema，再按 `EncodeOptions.partition`（默认 `Partition::Spatial`）切分 Chunk。每个 Chunk 内提取原始 `f64` 位模式、构建共享 Arc、编码列式属性并序列化为 Protobuf，按所选编解码器压缩（支持 `ShuffleZstd` codec `4` 与逐块比较取小的 `AutoZstd`），计算 CRC32C 后写出索引与 Footer。

大批量导出（NDJSON 与 PostGIS）先按限长读取记录，把几何以 EWKB 字节写入单个临时 `Spool` 文件并统计全局 Schema 与中心范围。首遍扫描结束后写出 Metadata，再在同一文件内按 8 MiB 窗口分入 256 桶原位排序，最后通过最小堆归并（每段读缓冲 1 KiB 至 128 KiB）按有界 Chunk 交给 `Writer`。

`Writer<W>` 只在实现块要求 `W: Write`，`Reader<R>` 只在实现块要求 `R: Read + Seek`，`Spool<S: Write>` 仅保留 `BufWriter` 所需的最小 `Write` 约束。

## 3. 拓扑与空间索引

拓扑判等直接比较 `f64::to_bits()` 得到的 `[u64; 3]`。只有位模式完全相同或完全反向相同的路径才会共享，正负零与相差 1 ULP 的坐标都会保留各自位模式。切分仅发生在已有顶点（端点、邻接变化点、重复节点与环起点）上。

`ArcBuilder::intern` 在未反转时直接借用输入切片做哈希与比较，仅在反转路径时复用内部 `scratch` 缓冲区。每个 Feature 完整落在一个 Chunk 内，Arc 引用只在当前 Chunk 内有效。

首次空间查询时，Rust 与浏览器端都会按目录顺序构建 16 叉内存索引 `PackedTree`（构建复杂度 `O(N)`），后续查询跳过不相交子树。

## 4. 增量读取与浏览器内存边界

- **原生端**。`Reader::dataset_skeleton` 返回完整上下文与空要素列表。`for_each_feature` 逐块回调并在回调返回错误时立即终止。`feature_at` 扫描行范围并只展开目标 Chunk。
- **浏览器端**。Protobuf 坐标为 packed `fixed64` 位模式，WASM 输出到 JS 独立拥有的 `BigUint64Array` 后再按 `Float64Array` 视图解释。后续 `memory.grow`、释放 decoder 或关闭 Worker 不会影响已交付结果。

## 5. 资源预算与完整性

默认上限定义在 `topobuf::Limits` 中，生产环境应按数据规模显式配置。

| 项目 | 默认上限 |
| --- | ---: |
| 内存式输入 | 256 MiB |
| 单个 Protobuf | 32 MiB |
| 解码对象估算 | 512 MiB |
| 单次全量展开要素 | 1,000,000 |
| Arc 与字符串数 | 各 1,000,000 |
| 存储坐标位置 | 4,000,000 |
| 展开坐标位置 | 8,000,000 |
| 图层与每层属性 | 4,096 / 1,024 |
| 递归层级 | 16 |
| Spool 磁盘 | 16 GiB |

Protobuf 分配前先做结构预检，解压前先检查声明长度，所有尺寸计算均带溢出检查。`Writer::write_batch` 遇到 `is_budget_exceeded()` 会二分拆批且不改动要素、顺序与精度。CRC32C 只检测意外损坏，不替代外部签名或鉴权。

## 6. HTTP Range 调度

打开 URL 时先读 Footer、Header、Metadata 与 Index，之后只拉取与视口相交的 Chunk。服务端需保证强 `ETag`、`Content-Length` 与 `Content-Range` 一致，并禁用整文件 `Content-Encoding`。Worker 池默认 2 个独立 WASM 实例，运行中任务被取消或超时后会终止并重建对应 Worker。

关于真实数据体积、解压耗时与字节分解，请看 [基准报告总览](benchmarks/README.md)。
