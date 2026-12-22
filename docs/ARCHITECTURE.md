# 架构、执行模型与资源管理

## 模块职责

| 模块 | 职责 |
|---|---|
| `topobuf` | 数据模型、`SpatialReference`、数值检查、几何、拓扑、属性列、编解码、容器、预算和 `Spool` |
| `topobuf-postgis` | Domain、typmod 与 CRS 目录解析，数据库类型适配，TLS，只读快照和批量游标 |
| `topobuf-cli` | 参数解析、格式路由、输入预算、原子输出和逐块导出 |
| `topobuf-wasm` | 浏览器目录与 Chunk 解码、列式校验和独立 TypedArray 输出 |
| `@topobuf/js` | URL 与本地输入、目录、HTTP Range、BBox 粗筛、缓存和并发读取控制 |
| `@topobuf/worker` | 有界队列、独立 WASM 实例、任务取消、超时重建和 Transferable 输出 |

[`crates/topobuf/proto/topobuf.proto`](../crates/topobuf/proto/topobuf.proto) 是协议模型的唯一来源，对应的 `prost` 绑定已预先生成并签入 `crates/topobuf/src/proto.rs`，日常构建无需调用 `protoc`。Rust 核心代码使用 safe Rust，依赖库、压缩工作区和宿主资源各自受检查和预算约束。

## 编码执行路径

内存编码先解析输入构造 `Dataset`，扫描全局范围与 Schema，再按 `EncodeOptions.partition`（默认 `Partition::Spatial` 跨图层 Morton 排序）切分 Chunk。每个 Chunk 内提取 Float64 原始位模式、构建共享 Arc、编码列式属性并序列化为 Protobuf，随后按所选模式压缩（支持 `ShuffleZstd` codec 4 与逐块对比选小的 `auto-zstd`）、计算 CRC，最后写出索引和 Footer。

大批量导出（数据库游标或 NDJSON）先按限长读取记录，把几何以 WKB 字节顺序写入临时 `Spool`，同时统计全局 Schema 和包围盒中心范围。首遍扫描完成后写出完整 Metadata，再在同一个临时文件内按 8 MiB 窗口分入 256 桶做原位排序，最后通过最小堆归并各有序段（每段读缓冲 1 KiB 至 128 KiB），按有界 Chunk 顺序交给 `Writer`。

`Writer` 只依赖 `Write` 做顺序输出。原生 `Reader` 通过 `Read + Seek` 从文件尾部定位索引，只读取选中的 Chunk。浏览器端把目录偏移映射为 HTTP Range 或 `Blob.slice`，以单个 Chunk 为调度单位。

## 拓扑构建

拓扑判等直接比较由 `f64::to_bits()` 得到的 `[u64; 3]`。只有位模式完全相同或完全反向相同的路径才会共享。正负零以及相差 1 ULP 的坐标都会保留各自的位模式。

切分只发生在已有顶点上。端点、邻接关系变化点、重复节点和环起点作为分割位置。候选 Arc 按正反向规范化后先查哈希表，命中后再逐点比较完整坐标序列。原始路径顺序和重复次数通过引用还原。

同一批传给 `Writer` 的输入可以包含多个图层，并在块内共享 Arc。`write_dataset` 与 `encode` 默认使用 `Partition::Spatial`，会跨图层按 XY Morton 键合并分块，只有在 `layer` 或 `sequential` 模式下才按图层分开成块。每个 Feature 完整落在一个 Chunk 内，Arc 引用只在当前块内有效。几何重合与业务网络拓扑是两回事，后者由应用自行建模。

## 增量读取

`Reader::dataset_skeleton` 返回完整数据集上下文和空的要素列表。`for_each_feature` 逐块遍历，回调返回错误时会立即终止当前遍历。图层过滤在展开几何和属性对象前完成，但共享 Arc 和块 Protobuf 仍会作为整块数据读入。

`feature_at` 扫描块行范围，只展开目标图层所在的那个 Chunk。CLI 的 GeoJSON、WKB/EWKB NDJSON 和单要素输出都走增量路径。TopoJSON 输出则会在完整选择集上重建拓扑，受整文件全量读取预算限制。

## 属性与上下文

显式 Schema 随 `Dataset` 一直保留，缺失时通过全局推断生成固定列类型。字符串字典复用列名和字符串值，`presence` 与 `validity` 位图分别还原键缺失和 NULL。高层 `Feature` 对象是方便调用的展开形式，底层文件始终保持列式存储。

`SpatialReference` 分开存放源 SRID、EPSG、authority 和 WKT。自定义 Meta 与图层定义通过 GeoJSON/TopoJSON 扩展成员和 NDJSON Context 传递。应用改动字段结构时，需要同步更新显式 Schema。

## 浏览器内存所有权

Protobuf 中的坐标是 packed `fixed64` 位模式，WASM 输出后按位模式解释为 `Float64Array`。JavaScript 独立拥有输出 Buffer，Worker 通过 Transferable 转移所有权。后续 WASM 分配或触发 `memory.grow`，都不会影响已经交付的结果。

从输入拷贝到 WASM，再到 Protobuf/解压工作区，最后生成 JS 输出，每一阶段的分配和复制边界都是清晰的。原生列式接口按 offsets 和引用直接暴露数据，调用方需要 `Feature` 对象时再自行展开。压缩帧缓存与可变结果缓冲分开存放，防止互相污染。

## 资源预算

默认上限定义在 `model::Limits` 中，生产环境应根据数据规模和机器内存显式配置：

| 默认项目 | 数值 |
|---|---:|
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

Protobuf 分配前会先做结构预检，解压前先检查声明长度，乘法、加法和偏移计算都带溢出检查。几何共享展开和属性字典展开分别计入解码成本。`read_all` 会另外累计整文件全量读取预算，逐块 API 只管理目录和当前块。

`Writer` 在写出块字节前先检查结构和展开预算。`write_batch` 遇到 `BudgetExceeded` 时会二分拆批，不改动要素、字段、顺序和精度。单要素超限、结构错误或 I/O 错误直接返回给调用方。

这些预算只是结构约束和保守估算。实际 RSS 还包括分配器缓存、网络与数据库缓冲、压缩工作区以及多个 Worker。部署时仍需要配合操作系统内存/CPU 限额、并发上限和超时。当前线程的 WASM 线性内存可能维持高水位，关闭 Worker 后浏览器会回收实例内存。

## 完整性与输出保护

CRC32C 只检测意外的字节损坏，不防篡改。文件来源是否可信，由外部签名或鉴权保证。`read_chunk_proto` 只做 framing、CRC 和预检，高层 `read_chunk` 会继续校验几何和属性结构，浏览器端 `columnar` 校验器则直接检查列式结构。

BBox 是保守的空间目录，块解码时会核对包含关系。全文件 `validate` 会检查所有块。CLI 先写同目录临时文件，成功后再原子替换，异常时保留原目标文件。

## HTTP 与任务调度

打开 URL 时只读取 Footer、Header、Metadata 和 Index，之后按需拉取相交 Chunk。服务端需要保持强 ETag、`Content-Length` 与 `Content-Range` 一致。客户端带 `If-Range` 绑定版本，处理 206、受限的初次 200 回退、416、超时和取消。

首次查询空间目录时，会按目录顺序构建 16 叉内存索引 `PackedTree`（构建复杂度 `O(N)`），后续查询跳过不相交的子树，最坏情况下仍需扫描全部块。Worker 池默认启动两个独立解码实例，任务队列、输入字节和执行超时分别受限。运行中的任务被取消时，池会终止并重建对应的 Worker 实例。完整 API 见 [BROWSER.md](BROWSER.md)。

## 实测说明

[基准报告总览](benchmarks/README.md) 分别记录了 building 和 LUCC 的原始文件体积、压缩体积、完整对象展开耗时和进程峰值 RSS。在 LUCC 数据集上，坐标载荷占 TopoBuf 原始编码文件的 97.65%，属性、位图和字典合计只有 0.4039 MiB。优化文件体积或解压速度时，坐标布局和解压路径是首要关注点。
