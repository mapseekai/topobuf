# 架构、执行模型与资源管理

## 模块职责

| 模块 | 职责 |
|---|---|
| topobuf | 数据模型、SpatialReference、数值检查、几何、拓扑、属性列、编解码、容器、预算与 Spool |
| topobuf-postgis | Domain/typmod/CRS 目录解析、数据库类型适配、TLS、只读快照及批量游标 |
| topobuf-cli | 参数与格式路由、输入预算、原子输出、逐块导出 |
| topobuf-wasm | 浏览器目录与 Chunk 解码、列式校验、独立 TypedArray 输出 |
| @topobuf/js | URL/本地输入、目录、Range、BBox 候选块、缓存和读取并发 |
| @topobuf/worker | 有界队列、独立实例、任务取消、超时与 Transferable 输出 |

`crates/topobuf/proto/topobuf.proto` 是协议模型的单一来源，由 vendored protoc 生成 prost 绑定。Rust 核心以 safe Rust 编写；依赖、压缩工作区和宿主资源由各自的检查与预算管理。

## 编码执行路径

内存数据路径为：输入解析 → Dataset → 全局范围与 Schema → 分块 → Float64 原始位模式 → 共享 Arc → 列式属性 → Protobuf → 压缩与 CRC → 索引及尾部。

大批量路径为：数据库游标或 NDJSON → 限长记录 → 临时 Spool 与全局统计 → 完整 Metadata → 二次磁盘读取 → 有界 Chunk → 顺序 Writer。Spool 的几何体以 WKB 字节保存，Schema 与范围通过首遍统计确定。

Writer 使用 `Write` 顺序输出；原生 Reader 使用 `Read + Seek` 从尾部定位索引并读取选定块。浏览器将目录偏移映射为 HTTP Range 或 Blob.slice，以独立 Chunk 作为调度任务。

## 拓扑构建

坐标键采用由 `f64::to_bits()` 得到的 `[u64; 3]`。完全相同或完全反向相同的路径参与共享；正负零与相邻 1 ULP 坐标各自保留原始位模式。

构建在已有顶点上划分路径，端点、邻接关系变化点、重复节点和环起点形成分割位置。Arc 正反向规范化后通过哈希查找，命中时继续比较完整坐标序列。原始路径顺序和重复次数由引用恢复。

同批 Writer 输入可包含多个图层并共享 Arc；便利写出函数按图层组织块。每个 Feature 完整归入一个 Chunk，Arc 引用作用域为当前块。几何位置与业务网络关系由应用分别解释。

## 增量读取

`Reader::dataset_skeleton` 返回完整数据集上下文及空要素列表。`for_each_feature` 逐块处理，在回调返回错误时结束当前遍历。图层选择在几何与属性对象展开前执行；共享 Arc 与块 Protobuf 仍作为块级数据读取。

`feature_at` 扫描块行范围并展开目标层所在块。CLI 的 GeoJSON、WKB/EWKB NDJSON 和单要素输出使用增量路径；TopoJSON 输出基于完整选择集重新构建拓扑，服从总物化预算。

## 属性与上下文

显式 Schema 随 Dataset 保留；缺少显式定义的输入通过全局推断建立固定列类型。字典复用名称与字符串值，presence/validity 分别恢复缺失键与 NULL。高层 Feature 对象是便利物化形式，底层文件保持列式表示。

SpatialReference 分别承载源 SRID、EPSG、authority 和 WKT；Meta 与图层定义通过 GeoJSON/TopoJSON 扩展及 NDJSON Context 传递。应用修改字段结构时同步更新显式 Schema。

## 浏览器内存所有权

Protobuf 坐标以 packed fixed64 保存位模式，WASM 经位模式解释输出 Float64Array。JS 独立拥有输出 Buffer，Worker 使用 Transferable 移交所有权，后续 WASM 分配与 memory.grow 保持已交付结果有效。

输入到 WASM、Protobuf/解压工作区与 JS 输出具有明确的分配和复制阶段。原生列式接口按 offsets 和引用消费数据；需要 Feature 对象时由消费层执行相应物化。已交付数组由调用方管理，压缩帧缓存与可变结果分离。

## 资源预算

默认配置见 `model::Limits`，生产配置按数据规模与宿主资源明确设置。

| 默认项目 | 数值 |
|---|---:|
| 内存式输入 | 256 MiB |
| 单个 Protobuf | 32 MiB |
| 解码对象估算 | 512 MiB |
| 单次物化要素 | 1,000,000 |
| Arc / 字符串数 | 各 1,000,000 |
| 存储坐标位置 | 4,000,000 |
| 展开坐标位置 | 8,000,000 |
| 图层 / 每层属性 | 4,096 / 1,024 |
| 递归层级 | 16 |
| Spool 磁盘 | 16 GiB |

Protobuf 分配前执行结构预检，解压前检查声明长度，乘加和偏移使用溢出检查。几何共享展开及属性字典展开分别计入解码成本。`read_all` 另行累计完整物化预算，逐块 API 管理目录与当前块。

Writer 在写出块字节前执行结构与展开预算校验。`write_batch` 对 `BudgetExceeded` 二分拆批，保持要素、字段、顺序和精度；单要素超限、结构错误或 I/O 错误返回给调用方处理。

预算是结构约束与保守内存估算。实际 RSS 还涵盖分配器容量、网络和数据库缓冲、压缩器工作区及多个 Worker；部署端应配合操作系统内存/CPU 限额、并发预算与超时。WASM 当前线程实例的线性内存可保持高水位，关闭 Worker 后实例由浏览器回收。

## 完整性与输出保护

CRC32C 负责检测意外字节损坏。`read_chunk_proto` 完成 framing、CRC 与预检，高层 `read_chunk` 继续校验几何和属性结构；浏览器 `columnar` 校验器直接检查列式结构。生产方信任通过外部来源认证与应用安全机制建立。

BBox 为保守空间目录，块解码时验证包含关系；全文件 `validate` 检查所有块。CLI 使用同目录临时文件，成功后原子提交，异常时保持已有目标内容。

## HTTP 与任务调度

URL 打开读取 Footer、Header、Metadata 与 Index；按需读取相交 Chunk。服务保持强 ETag、Content-Length 与 Content-Range 一致，客户端以 If-Range 绑定版本，处理 206、受限初次 200 回退、416、超时及取消。

空间目录采用 O(Chunk 数量) 的 BBox 扫描。Worker 默认两个独立解码实例，任务队列、输入字节和执行时长分别有上限，活动任务取消后重建对应实例。完整 API 见 [BROWSER.md](BROWSER.md)。

## 实测说明

[基准总览](BENCHMARKS.md) 按原始文件、压缩文件、完整对象物化和独立进程 RSS 分别记录 building 与 LUCC 结果。LUCC 的坐标载荷占 TopoBuf 原始编码文件的 97.65%，属性及字典合计 0.4039 MiB；这为坐标布局和解压路径的评估提供了实际依据。
