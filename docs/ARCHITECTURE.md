# 架构、执行模型和安全边界

## Workspace

`topobuf` 核心库：model、reference、numbers、budget、wkb、geojson、topojson、coordinates、topology、columns、codec、wire、container、spool。

`topobuf-postgis`：catalog 解析 Domain、geometry typmod 和真实 CRS；数据库类型适配、安全标识符、TLS连接、只读游标和磁盘缓存。

`topobuf-cli`：参数、格式路由、输入预算、原子文件输出。CLI使用核心库，协议逻辑不重复实现。

`proto/topobuf.proto` 是唯一协议模型，build.rs使用vendored protoc生成prost绑定。核心源码禁止unsafe；依赖的原生压缩库不因此成为无风险代码。

## 执行路径

小数据：输入解析→Dataset→全局范围/字段类型→分块→Float64原始位模式→共享Arc→列式属性→Protobuf→压缩→CRC→索引/尾部。

大批量：数据库游标或NDJSON→限长单行→临时Spool及统计→结束输入→全局Metadata→磁盘二次读取→有界Chunk→顺序Writer。

Metadata在块前且含全局schema/范围，因此未知输入仍使用两遍或临时存储；这不是量化要求。Spool几何体保存WKB字节，不经JSON坐标文本中转。

Writer仅需要Write，可顺序生成；Reader需要Read+Seek，先读尾部索引，再定位Chunk。当前没有socket正向边收边解码的reader。浏览器包提供HTTP Range客户端和有界Worker后端，服务端没有内置线程池；独立Chunk是任务单位。

## 拓扑

使用[u64;3]作为坐标键，每轴来自f64::to_bits()；仅位模式完全一致时识别共享路径。+0与-0不合并，1 ULP差异不合并。连续重复顶点及零长度段保留。只在已有顶点上分割。端点、路径连接关系变化点、环起点构成分割点；路径及其逆序规范化后去重，发生哈希碰撞仍比较实际坐标。闭合环保留起点，允许较细Arc，不强求绝对最小Arc表。

不自动创建几何交点。平面交叉道路也可能是立交，几何相交不等于业务网络连通；任意求交/吸附需要单独策略。两条几何形状相同但采样点不同的路径不保证被识别为共享边。

多个Layer可通过低层Writer同批写入并共享Arc；便利函数按Layer写块。块边界不裁切要素、不重复要素，不跨Chunk共享Arc。一个特别大的Feature仍必须整体满足单Feature/Chunk预算，不能靠增大块数解决。

## 增量输出

`Reader::dataset_skeleton` 提供不含要素的完整数据集上下文；`for_each_feature` 按块消费并在回调返回错误时停止。选择图层时先删去无关层再展开属性和几何，但 Chunk 的共享 Arc 和 protobuf 仍需解析。`feature_at` 扫描块的行范围后只展开目标层所在块；当前不是带 Feature ID 索引的 O(1) 查询。

CLI GeoJSON 和 WKB/EWKB NDJSON 输出不再使用 read_all；NDJSON 首行包含上下文头。单要素 WKB/EWKB 无 bbox 时按元数据定位层内行；bbox 场景按相交块顺序扫描。TopoJSON 依然是完整选择集上的重建操作，受总物化预算约束。

## 属性

显式 Schema 通过 Dataset 保留并直接使用；只有缺少显式定义的输入才全局推断，再按固定 Schema 编码各块，避免第一块全NULL推断错类型。使用字典去重名字和值，使用presence/validity恢复缺失/NULL。JSON行对象是上层便利表示，底层wire为列式；解码回Feature时会重新分配对象。

坐标使用packed fixed64；恢复使用f64::from_bits而不是u64 as f64。Arc反转按元组执行。其他offset/引用仍用varint；prost会分配Vec，不能宣称整个网络buffer零拷贝。TS/WASM已提供经结构校验的列式解码和独立TypedArray输出；仍非全链路零拷贝。

## 预算

默认配置见 `model::Limits`；生产系统按数据和机器明确配置。

| 默认限制 | 数值 |
|---|---:|
| 内存式输入 | 256 MiB |
| 单个protobuf | 32 MiB |
| 解码对象估算 | 512 MiB |
| 单次物化Features | 1,000,000 |
| Arc / 字符串数 | 各1,000,000 |
| 存储坐标点预算 | 4,000,000 |
| 展开坐标点预算 | 8,000,000 |
| 图层 / 每层属性 | 4,096 / 1,024 |
| 递归层级 | 16 |
| Spool磁盘 | 16 GiB |

protobuf预检先于prost分配；解压输出上限先于解压；索引、长度、乘加运算必须检查。共享Arc展开可放大几何，字典重复值展开也可放大内存，这两类都计入解码预算。跨Chunk物化也累计检查；逐Chunk验证不保留完整Dataset。

Writer 在实际写出 Chunk 前用相同限制执行解码校验。`write_batch` 对 typed BudgetExceeded 二分拆批，结构错误和 I/O 错误直接返回；它不会通过丢弃字段、降精度或裁切要素满足预算。增加了验证成本，本轮不宣称吞吐提升。单块预算通过与 read_all 的总预算通过是不同条件。

这些是结构预算和保守内存估算，**不是硬性RSS上限**。分配器容量、压缩库工作区、数据库驱动接收缓冲等可能增加峰值。高风险服务仍需操作系统内存/CPU限额、并发预算和超时。

输入JSON整体解析受输入字节上限限制，但没有声称完全流式JSON DOM解析。大JSON用逐行NDJSON。索引和全局schema驻留内存，Chunk数很多时仍会增大。

## 验证与信任

CRC32C检测意外损坏，不提供签名或鉴权。`read_chunk_proto`校验frame/CRC和结构预检，但返回的protobuf仍需完整codec校验；高层`read_chunk`已经执行该校验。bbox是生产方提供的保守空间目录，未下载块之前不能证明其真实性。

CLI用同目录临时文件，成功后原子persist；默认拒绝覆盖。数据库测试只连接显式指定的独立测试实例，不扫描用户数据库。导出过程中发生错误不会将部分文件替换为目标成品。

## HTTP接入

可先请求尾24字节，再请求Index/Metadata，最后读取相交Chunk范围。服务应稳定Content-Length/ETag，使用If-Range防止对象在请求间变化；按TopoBuf内部Chunk压缩时应避免服务端再次整文件Content-Encoding压缩导致字节范围变化。HTTP支持200全文件回退/206/416、鉴权/CORS和缓存生命周期需由未来适配器负责。

空间Index是线性扫描O(Chunk数量)，不是RTree；返回相交块整批Feature，不是精确过滤、裁切或路由分析。

## 浏览器实现

具体TS/WASM API、所有权、Worker队列和HTTP部署见[BROWSER.md](BROWSER.md)。关闭decoder释放Rust持有对象，但当前线程已增长的WASM线性内存不会因此自动缩小；Worker关闭后实例由浏览器回收，已交付的独立TypedArray由调用方管理。
