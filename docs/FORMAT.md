# TopoBuf 0.2 Wire Format

状态：参考实现草案。扩展名 `.topobuf`；wire version `0.2`，crate version `0.3.0-alpha.1`。本文件与 `crates/topobuf/proto/topobuf.proto` 共同定义当前实现。与早期对话草案存在明确修正，见 CHANGELOG。

文中的 MUST 表示必须，SHOULD 表示推荐。本文件与 schema 共同定义有效文件；结构歧义应在规范与实现之间核对后处理。

## 1. 逻辑模型

```
DatasetMetadata (CRS / dimensions / FLOAT64_BITS / global layer schemas)
  Chunk 0 (dictionary + arcs + layer row batches)
  Chunk 1 (dictionary + arcs + layer row batches)
  ...
ChunkIndex
```

Dataset 使用统一 CRS、统一 XY 或 XYZ 维度、强制 FLOAT64_BITS 坐标编码。每个 Chunk 独立保存字符串字典和 Arc 表。引用 MUST 落在本 Chunk，形成独立的解码单位。

同一逻辑 Layer 具有稳定的名称、几何类型、ID 类型和属性 Schema。Metadata.layers 中 `LayerSchema.id` MUST 等于数组索引；名称 MUST 唯一。Chunk Layer 的 `layer_id` 指向此 schema，`row_start` 为该 Layer 的全局行起点。

在文件顺序上，同一 Layer 的行批次 MUST 连续且各行归属唯一，所有批次行数之和 MUST 等于 Metadata 中 feature_count。一个 Chunk 内同一 Layer 至多出现一次。Chunk ID 在同一文件中 MUST 唯一；参考 writer 生成连续 0-based ID。

## 2. 数值、字节序与坐标轴

固定容器字段均为 little-endian。Protobuf `fixed64` 使用 8 字节小端字；本格式把原始 `f64::to_bits()` 结果作为 uint64 位模式写入 packed fixed64，通过 from_bits 恢复。

**所有受支持的有限 XY/XYZ 坐标 MUST 逐位无损。** 对应输入、输出维度必须满足：

```rust
assert_eq!(source_coordinate.to_bits(), decoded_coordinate.to_bits());
```

无损验收以原始与恢复坐标的 64 位模式完全相等为准。MUST 保留 `+0.0` / `-0.0`、次正规数、相邻可表示值以及有限 f64 的全部尾数。相差 1 ULP 的坐标分别保留各自位模式。

`DatasetMetadata.coordinate_encoding` MUST 为 FLOAT64_BITS=1。字段编号 3 是 reserved，保持保留状态。有效的 0.2 坐标直接以原始 FLOAT64_BITS 编码。

```text
encode: f64 → to_bits() → u64 → packed fixed64
 decode: fixed64 → u64 → from_bits() → f64
```

权威坐标 MUST 以原始 64 位存储词保存，每个值通过位模式转换写入及恢复。拓扑判等使用完全相同的坐标词。NONE/Gzip/Brotli/Zstd 作用于编码后的字节流，解压后恢复相同字节，从而保持完整坐标契约。

坐标使用 x,y[,z] 顺序；EPSG:4326 为经度、纬度。XYZ 第三轴按输入值原样保留，垂直基准由源数据与应用上下文解释。CRS 选择非零 EPSG、非空 WKT 或未知之一；设置参考标识保持原始坐标。

普通坐标 MUST 为有限 Float64。WKB POINT EMPTY 的全 NaN 输入按空几何哨兵识别，以 EMPTY 语义保存；NULL 使用独立的有效性位图表达。维度与几何类型要求见第 4 节。

本契约覆盖**有序几何坐标序列的位级无损**。封装层的字节序、EWKB 头部/SRID 冗余写法、JSON 空白/指数写法和 TopoJSON Arc 编号可按输出规则规范化；对应坐标的 64 位值、重复次数、环起点和方向 MUST 保留。

### 2.1 CRS 定义与来源标识

0.2.1 在 `Crs` 中增加以下可选字段，并沿用文件头版本、现有字段号及坐标存储：

| 字段 | 编号 | 含义 |
|---|---:|---|
| epsg | 1 | 已明确确认的 EPSG 编号，0 表示未给出 |
| wkt | 2 | 非 EPSG 或自定义 CRS 的定义；当前与 epsg 二选一 |
| source_srid | 3 | 可选源数据库 SRID，与 EPSG 编号独立 |
| authority | 4 | 权威机构名称 |
| authority_code | 5 | 对应机构的代码字符串 |

`source_srid` 表达源数据库标识，`epsg` 表达已确认的权威编号，二者语义独立。`authority` 与 `authority_code` MUST 同时非空或同时缺省。同时提供 EPSG 和 authority 时，两者 MUST 一致。CRS 处于未知状态时可单独保留 source_srid；EWKB 导出优先使用 source_srid，否则使用已知 EPSG。

0.2.1 及后续 reader 可读取已有 wire 0.2 文件。保存新增 CRS 来源字段的重新写出流程应使用具备这些字段的 reader。历史 CRS 定义依据源数据库确认；从历史 0.1 数据迁移时使用原始 WKB/EWKB/PostGIS 重新导出。

## 3. Arc 表与方向

ArcTable.offsets 为 **scalar coordinate offset**。若 N 条 Arc，offsets 长度为 N+1，首值 0，尾值 coordinates.len()，单调不减；所有 offset 必须与 dimensions 对齐。每条 Arc 至少两点。

ArcTable.coordinates 的每个元素都是绝对坐标的原始64位位模式。字段3使用packed fixed64；旧字段 2 保持 reserved 状态。每个坐标词独立表示一个绝对 Float64 值。

```text
Arc0: [100.0,200.0], [110.0,200.0], [110.0,210.0]
Arc1: [110.0,210.0], [120.0,210.0]
offsets: [0,6,10]
coordinates: bits([100,200,110,200,110,210,110,210,120,210])

bits(+0.0) = 0x0000000000000000
bits(-0.0) = 0x8000000000000000
bits(0.1)  = 0x3fb999999999999a
```

Arc 引用：

```
ref = 2 * arc_id + reversed
arc_id = ref >> 1
reversed = (ref & 1) != 0
```

ref 是 uint32，因此 arc_id 最大为 2^31-1，且必须小于实际 Arc 数。JS 编码应先检查范围，再通过算术或显式无符号转换生成 uint32 引用。

反向按完整坐标元组逆序，并保持每个元组的 X/Y/Z 轴顺序。多Arc拼接时，相邻端点MUST位模式完全相同；第二条及以后只移除分段引入的一个重复首点。原始路径中的连续重复顶点 MUST 保留。连接端点位模式一致时进行拼接，断链输入返回结构错误。

Arc 允许按已有顶点进行细粒度分割。格式校验保证引用合法、共享一致和有序几何恢复；Arc 复用效果由输入顶点与块组织确定，业务网络关系由应用另行建模。

## 4. Geometry buffers

所有 offset 使用前缀和：N 个父元素对应 N+1 个 offset，首值0、单调不减、尾值严格等于子元素总数。以下各层按表中指定单位索引：

| 类型 | 父子层级 | 对应 buffers |
|---|---|---|
| Point | Feature → Point | geometry_offsets, coordinates |
| MultiPoint | Feature → Point | geometry_offsets, coordinates |
| LineString | Feature → ArcRef | geometry_offsets, arc_refs |
| MultiLineString | Feature → Line → ArcRef | geometry_offsets, part_offsets, arc_refs |
| Polygon | Feature → Ring → ArcRef | geometry_offsets, ring_offsets, arc_refs |
| MultiPolygon | Feature → Polygon → Ring → ArcRef | geometry_offsets, polygon_offsets, ring_offsets, arc_refs |

Point/MultiPoint 的 offset 单位为 **点数**，实际 scalar 起点为 pointIndex × dimensions。Point 一行区间长度为 0 或 1。Point坐标同样是packed fixed64绝对位模式（字段 3）。

LineString 非空时必须至少两点。Polygon 非空环拼接后至少四个位置，首尾数值一致（包括正负零等价，但两端各自位模式仍原样保存）；第一环为外环，其余为内环。环角色由所在顺序决定。参考实现保存输入环的起点与方向，几何清洗和展示规范化由应用选择相应阶段执行。

MultiLineString 可包含 EMPTY 子线，MultiPolygon 可包含 EMPTY 子面。MultiPoint 的子项为有限坐标点，也可用最外层空区间表达整体 EMPTY。

## 5. NULL、EMPTY 与 bitmap

Layer.geometry_validity：1 为非 NULL，0 为 NULL。NULL 行的最外层 offset 区间 MUST 为空。EMPTY Geometry 是 validity=1 且最外层区间为空；二者具有独立、明确的表示。

bitmap 使用 LSB-first：第 i 行对应 `bitmap[i/8] & (1 << (i%8))`。空 bytes 代表全为1；非空长度 MUST 等于 ceil(N/8)，最后一个字节的未使用高位 MUST 为0。

属性有两个 bitmap：presence 和 validity。

| presence | validity | 含义 |
|---|---|---|
| 0 | 0 | 不存在该 JSON 属性键 |
| 1 | 0 | 属性键存在，值为 NULL |
| 1 | 1 | 属性键存在，使用值列 |
| 0 | 1 | 非法 |

NULL/缺失行仍占值数组槽位，槽位 SHOULD 使用该类型零值；解码忽略其值。当前严格预算预检仍要求所有字符串槽位为合法字典索引；编码器统一使用索引0。

## 6. 字典、属性 Schema 和 ID

Chunk.StringTable.values[0] MUST 为 ""，NULL 状态使用位图表达。字符串为合法 UTF-8。图层名、列名、字符串值和字符串 ID 引用同一 Chunk 字典。metadata 与全局 schema 的名称直接以字符串保存。

PropertyColumn 的名称和类型 MUST 与全局 PropertySchema 一致。每列只允许对应类型的一个 value buffer，长度 MUST 为该块 Layer.feature_count；其他 value buffers MUST 为空。属性列名称 MUST 唯一，列集合必须与 schema 一致。

Wire 类型：BOOL、INT32、UINT32、INT64、UINT64、FLOAT32、FLOAT64、STRING、TIMESTAMP_MILLIS。时间戳为 Unix epoch 毫秒，时区语义由应用上下文补充。浮点属性必须有限。

高级自动推断默认生成 BOOL、INT64、UINT64、FLOAT64、STRING；低层 Protobuf API可表达全部 wire 类型。全局推断由非 NULL 值确定类型，全 NULL 且缺省 Schema 的字段使用 STRING。安全范围内的整数/浮点混合可提升 FLOAT64，整数与浮点混合会检查 2^53 安全精度条件，满足条件后再提升类型。超过 64 位的整数及任意精度 DECIMAL 应由应用明确转为字符串。

IdColumn 支持无外部 ID、UINT64、STRING、INT64。显式 ID 使用 validity 表达缺失；NULL ID 与缺失 ID 都映射为无外部 ID。无外部 ID 模式保留 ID 缺省状态；内部地址使用 `(layer_id,row_start+local_row)`。外部 ID 可以重复，业务唯一性由调用方管理。

JSON 模型以非负 Unsigned / 负数 Signed 规范表示整数值。JS 调用方 MUST 用 BigInt 或十进制字符串处理超出 2^53-1 的整数，物理字段类型由显式 Schema 保存。

### 6.1 高层数据集保真

`Dataset.schemas` 按图层名称保存 `LayerDefinition { id_type, properties }`，`Dataset.metadata` 承接文件中的自定义元数据。解码器 MUST 将已有 Schema 作为显式定义保留；重新编码只重算图层编号、行数和块范围，并沿用已声明的属性类型。全 NULL 列、零行图层、TIMESTAMP_MILLIS 和 FLOAT32 均遵守此规则。

显式 Schema 缺省时执行全局推断。增加或改变属性字段时，调用方应更新 Schema，或显式删除对应定义后重新推断。显式定义中的未知类型、非法 ID、与要素不匹配的属性或未声明列均拒绝。

高层 JSON 属性的 Float64 转换要求原始十进制值与转换后最短十进制表示在规范化后相同；尾随零和指数写法允许不同。`0.1` 可以按常规 Float64 交换，额外有效位会被静默舍去的十进制数必须返回精度错误。任意精度业务量以显式十进制字符串交换，Float64 属性按本规则校验。显式 FLOAT32 列只接受可精确回写的 Float32 值或其往返文本表示，拒绝溢出。

## 7. BoundingBox

BBox 保存源 CRS 中的有限 f64 min/max（protobuf double 字段 3/4，旧字段 1/2 保留），长度为 dimensions，且 min≤max。坐标轴上下界分别校验，BBox 是派生目录，几何的原始零符号独立保留。Layer BBox 包含实际几何，Chunk 包含其 Layer，Dataset 包含全部 Chunk。允许保守范围；全空几何可省略 BBox，NULL/EMPTY 始终按几何位图和 offsets 识别。

ChunkIndex 的 bbox MUST 与 Chunk.bbox 一致。读取并解码块时验证包含关系。CRC 校验字节完整性。空间查询使用生产方提供的目录；需要检查全部包含关系时运行全文件 validate，来源可信性由外部认证或签名机制确认。

## 8. 固定文件头：16 bytes

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TOPB |
| 4 | 1 | major=0 |
| 5 | 1 | minor=2 |
| 6 | 2 | flags=1：当前强制 CRC profile |
| 8 | 4 | DatasetMetadata protobuf 长度 |
| 12 | 4 | Metadata 原始字节的 CRC32C |

后接恰好 metadata_length 字节的原始 Metadata Protobuf；长度由固定文件头提供。

## 9. Chunk Frame：32-byte header + payload

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TCHK |
| 4 | 1 | codec：0 none，1 gzip，2 Brotli，3 Zstd，4 ShuffleZstd（可选扩展） |
| 5 | 1 | flags=1 |
| 6 | 2 | reserved=0 |
| 8 | 8 | 解压后的 protobuf 长度 |
| 16 | 8 | payload 存储长度 |
| 24 | 4 | 解压后的原始 protobuf CRC32C |
| 28 | 4 | reserved=0 |

压缩只作用于当前 Chunk 的 protobuf。每个 Chunk 都是完整独立压缩流，解压上下文包含在当前块内。NONE 模式两种长度 MUST 相等。解压实际输出必须与声明长度完全相等，限制检查先于按声明分配。

CRC32C 使用 Castagnoli 标准结果；"123456789" 的结果为 0xe3069283。**结果 0 是有效校验值，仍按正常 CRC 结果验证。** Metadata、Chunk、Index 三处校验均必须验证。内容来源认证由应用安全机制负责。

### 9.1 ShuffleZstd 可逆压缩扩展

帧 codec 4 先对已序列化的 Chunk 做字节重排，再使用 Zstd 压缩。仅处理下列路径中 wire type 2 的 packed fixed64 字段，每次出现单独处理。字段长度必须为 8 的倍数。

- Chunk.arcs.coordinates（4 → 3）
- Chunk.layers.points.coordinates（5 → 10 → 3）
- Chunk.layers.multipoints.coordinates（5 → 11 → 3）

从每个字段的第一个数据字节开始，每 1024 个标量为一组，最后一组使用实际剩余标量数。设组内标量数为 N，编码时令 `out[j*N+i] = in[8*i+j]`，其中 `0 ≤ i < N`、`0 ≤ j < 8`。其余字节原样保留，包括标签、长度、包围盒和属性。解码先解压，再执行逆置换。原始长度和 CRC32C 均以**重排前**的 Chunk Protobuf 为准。坐标仍是 FLOAT64_BITS。

写入策略 `auto-zstd` 对同一块分别尝试 codec 3 和 4，输出较短的帧，长度相同时选择 3。策略本身不占用线格式编号，同一文件可混用两种帧。

文件头和块目录沿用 wire 0.2。旧读取器会在读取 codec 4 帧时拒绝未知 codec。需要旧读取器兼容时使用默认 Zstd。

## 10. Index 与 Footer

Rust Reader 和浏览器 SDK 首次查询时按目录顺序构建内存索引，每 16 个连续块合并为一个 XY 包围盒，递归合并直到顶层最多 16 个节点。无范围的块不参与合并。查询按文件顺序返回与视口相交的候选块，仍需调用方按要素精筛。目录仍整体加载，文件中没有额外的树节点。

高层写入器默认使用 `spatial`。它根据所有图层的要素 XY 包围盒中心范围，每轴生成 16 位排序键，X 占偶数位，Y 占奇数位。相同 Morton 键按图层编号和图层内输入顺序排列，NULL 和 EMPTY 排在末尾。`layer` 对各图层单独计算范围和排序。`sequential` 按图层内输入顺序写入。后两种模式均在切换图层时开始新块。

写入器按要素数和坐标数切块，超过编码预算时可进一步拆分。每块内按图层组织行批次，共用一张 Arc 表。只有同块且坐标位完全相同的路径片段才能共享，允许方向相反。分块不裁切几何。排序键不参与坐标写入，显式 ID 与属性随要素移动，隐式行号按新顺序分配。分块策略不写入文件，读取器沿用 0.2 布局。底层 `Writer::write_chunk` 仍由调用方决定分块。

所有 Chunk 紧邻排列，其后为未压缩的 ChunkIndex protobuf，再后为24字节 Footer。

Index entry 的 offset 为 TCHK header 文件绝对起点，length 为32+stored payload length。entries 按物理文件顺序排列，范围 MUST 连续覆盖全部 Chunk frame，每个字节归属唯一，末尾恰好到达 Index 起点。

| Footer offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TEND |
| 4 | 8 | index offset |
| 12 | 8 | index length |
| 20 | 4 | index protobuf CRC32C |

必须满足 `index_offset + index_length = file_length - 24`，使用 checked arithmetic。Footer 为文件的最终 24 字节。

磁盘目录按文件顺序存放各块包围盒。首次查询构建内存索引的时间为 O(N)，N 为块数。后续查询可跳过范围不相交的子树，最坏情况下仍需检查全部块。原生 Reader 通过 `Read + Seek` 读取单块；浏览器 TypeScript SDK 将文件偏移映射为 HTTP Range 或 Blob 分段读取。

## 11. 校验和兼容

Reader::open 校验头尾、版本、元数据、索引范围与 CRC。Reader::read_chunk 进一步校验 Chunk framing、解压大小、CRC、引用、offset、属性、NULL 和几何拼接。Reader::validate 逐块读取并检查全局行数与顺序。

`read_chunk_proto` 只返回经 framing/CRC/预检的 Protobuf buffers；调用者必须再执行 codec::decode_chunk 才能信任几何结构。应用消费几何时使用经过完整结构校验的高层接口或列式视图。

0.2 reader 接受 major=0/minor=2、flags=1、第 9 节列出的 codec 和 reserved=0。普通新增 Protobuf 字段可按 wire 类型跳过；协议扩展需保持既有字段含义，改变核心解释方式时使用新的格式版本。有效 wire 类型由解析器明确校验。

从历史 0.1 迁移至原始精度 wire 0.2，MUST 使用权威 WKB/EWKB/PostGIS 重新导出，生成经过 FLOAT64_BITS 验证的新文件。

格式以解码后的坐标、结构与属性语义验收。Arc 划分、字典顺序、Chunk 策略和压缩库可影响输出字节；Golden vectors 对其指定的 profile 执行精确字节验证。

### 11.1 资源限制与批次写出

`max_coordinates` 在单个 Chunk 内统计 Arc 表以及所有 Point/MultiPoint buffer 的坐标点合计。共享 Arc 展开后的有序坐标另外受 `max_expanded_coordinates` 约束。字符串/属性展开估算和几何展开估算都计入 `max_decoded_bytes`。

参考 `write_chunk` 在输出本块任何字节之前执行解码结构和展开预算校验；`write_batch` 仅对可恢复的 `BudgetExceeded` 做二分拆批，保持要素顺序、完整几何和图层行范围。一个要素仍超限时返回错误。实际 I/O 和结构错误直接返回给调用方处理。发生写入错误后调用方必须放弃未完成 Writer。

整文件 `read_all` 另行累计总物化预算。逐块消费使用 `for_each_feature`，按当前块释放数据。结构预算与保守内存估算由库执行，进程硬性 RSS/CPU 限额由宿主操作系统配置。

## 12. Schema 与参考资料

完整可编译 schema 为仓库 `crates/topobuf/proto/topobuf.proto`。构建时生成 Rust bindings；协议字段以该单一来源为准。

参考模型与编码定义：
- TopoJSON specification: https://github.com/topojson/topojson-specification
- Rust f64 to_bits/from_bits: https://doc.rust-lang.org/std/primitive.f64.html
- Protobuf wire format: https://protobuf.dev/programming-guides/encoding/
- WKB / EWKB / ISO WKB: https://libgeos.org/specifications/wkb/
- PostGIS EWKB: https://postgis.net/docs/ST_AsEWKB.html

TopoBuf 文件由专用 Reader 解码，再通过转换适配器与其他格式交换。布局的实测空间占用及转换验证见 [基准总览](BENCHMARKS.md)。
