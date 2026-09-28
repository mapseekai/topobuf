# TopoBuf 0.2 Wire Format

状态：参考实现草案。扩展名 `.topobuf`；wire version `0.2`，crate version `0.2.1`。本文件与 `proto/topobuf.proto` 共同定义当前实现。与早期对话草案存在明确修正，见 CHANGELOG。

文中的 MUST 表示必须，MUST NOT 表示禁止，SHOULD 表示推荐。若结构定义与描述冲突，属于规范缺陷，不能由解码器猜测。

## 1. 逻辑模型

```
DatasetMetadata (CRS / dimensions / FLOAT64_BITS / global layer schemas)
  Chunk 0 (dictionary + arcs + layer row batches)
  Chunk 1 (dictionary + arcs + layer row batches)
  ...
ChunkIndex
```

Dataset 使用统一 CRS、统一 XY 或 XYZ 维度、强制 FLOAT64_BITS 坐标编码。每个 Chunk 独立保存字符串字典和 Arc 表。引用 MUST 落在本 Chunk；不得跨块引用。

同一逻辑 Layer 具有稳定的名称、几何类型、ID 类型和属性 Schema。Metadata.layers 中 `LayerSchema.id` MUST 等于数组索引；名称 MUST 唯一。Chunk Layer 的 `layer_id` 指向此 schema，`row_start` 为该 Layer 的全局行起点。

在文件顺序上，同一 Layer 的行批次 MUST 连续、不重叠，所有批次行数之和 MUST 等于 Metadata 中 feature_count。一个 Chunk 内同一 Layer 至多出现一次。Chunk ID 在同一文件中 MUST 唯一；参考 writer 生成连续 0-based ID。

## 2. 数值、字节序与坐标轴

固定容器字段均为 little-endian。Protobuf `fixed64` 使用 8 字节小端字；本格式把原始 `f64::to_bits()` 结果作为 uint64 位模式写入 packed fixed64，不进行数值类型强制转换。

**所有受支持的有限 XY/XYZ 坐标 MUST 逐位无损。** 对应输入、输出维度必须满足：

```rust
assert_eq!(source_coordinate.to_bits(), decoded_coordinate.to_bits());
```

零误差不是“误差小于某个阈值”，也不是保留指定小数位。MUST 保留 `+0.0` / `-0.0`、次正规数、相邻可表示值以及正常有限 f64 的全部尾数。对于约 120 度的两个相差 1 ULP 的坐标，编码器不得将其合并。

`DatasetMetadata.coordinate_encoding` MUST 为 FLOAT64_BITS=1。0 为未指定，其他值均拒绝。旧 transform 字段编号3保留且不得复用；0.2 编码器 MUST NOT 写入量化 Transform。

```text
encode: f64 → to_bits() → u64 → packed fixed64
 decode: fixed64 → u64 → from_bits() → f64
```

MUST NOT 对权威坐标使用量化、round、截断小数、f32降精度、浮点Delta后再相加、相对原点平移后重建，或以容差去重。这些步骤无法普遍保证所有输入位模式不变。NONE/Gzip/Brotli/Zstd作用于已经形成的二进制字节，不改变本契约。未来的XOR位预测仅在能够证明逐位可逆且另行定义版本时引入，当前不实现。

坐标使用 x,y[,z] 顺序；EPSG:4326 为经度、纬度。XYZ第三轴原样保留，不自动解释或转换垂直基准。CRS选择非零EPSG、非空WKT或未知之一；设置SRID不会执行重投影。

有限值之外的NaN/Infinity不作为普通坐标接受：输入明确报错，不归一化为有效坐标。WKB POINT EMPTY中的全NaN是空几何哨兵，保存其EMPTY语义，不保存任意NaN payload；NULL与EMPTY继续区分。无法表示的M/ZM等几何类型明确拒绝而不是截断。

本契约是**有序几何坐标序列的位级无损**，不是原始WKB封装或JSON文本字节逐字保真。字节序、EWKB头部/SRID冗余写法、JSON空白/指数写法和TopoJSON Arc编号可以规范化；对应坐标的64位值、重复次数、环起点和方向必须保留。

### 2.1 CRS 定义与来源标识

0.2.1 在 `Crs` 中增加可选字段，不修改文件头版本、现有字段号或坐标存储：

| 字段 | 编号 | 含义 |
|---|---:|---|
| epsg | 1 | 已明确确认的 EPSG 编号，0 表示未给出 |
| wkt | 2 | 非 EPSG 或自定义 CRS 的定义；当前与 epsg 二选一 |
| source_srid | 3 | 可选源数据库 SRID，与 EPSG 编号独立 |
| authority | 4 | 权威机构名称 |
| authority_code | 5 | 对应机构的代码字符串 |

`source_srid` MUST NOT 被自动当作 `epsg`。`authority` 与 `authority_code` MUST 同时非空或同时缺省。同时提供 EPSG 和 authority 时，两者 MUST 一致。没有 CRS 定义时仍可保留 source_srid，但不得声称数据已知属于该 EPSG。EWKB 导出优先使用 source_srid，否则使用已知 EPSG。

0.2.1 reader 可读取已有 0.2 文件。旧 reader 可以跳过新增字段，但无法保留它们的来源语义；跨版本重新写出需要新 reader。历史文件内错误的 CRS 标签不会被自动修正，需依据源数据库重新确认。0.1 的量化文件仍拒绝。

## 3. Arc 表与方向

ArcTable.offsets 为 **scalar coordinate offset**。若 N 条 Arc，offsets 长度为 N+1，首值 0，尾值 coordinates.len()，单调不减；所有 offset 必须与 dimensions 对齐。每条 Arc 至少两点。

ArcTable.coordinates 的每个元素都是绝对坐标的原始64位位模式。字段3使用packed fixed64；旧sint32字段2保留且不得复用。不存在逐Arc或跨Arc的浮点累加器。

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

ref 是 uint32，因此 arc_id 最大为 2^31-1，且必须小于实际 Arc 数。JS 编码不得依赖有符号左移结果直接作为无符号值；应使用算术或显式无符号转换并先检查范围。

反向意味着逆序完整坐标元组，不得逐标量颠倒X/Y/Z。多Arc拼接时，相邻端点MUST位模式完全相同；第二条及以后只移除分段引入的一个重复首点。原始路径中的连续重复顶点MUST保留，不能全局dedup。端点不一致直接判为断链，不插入连接线。

Arc 的分割允许比最大连续链更细。格式只保证引用表达和共享一致性，不保证所有可以合并的边均已合并，也不保证拓扑有效性或网络业务连通性。

## 4. Geometry buffers

所有 offset 使用前缀和：N 个父元素对应 N+1 个 offset，首值0、单调不减、尾值严格等于子元素总数。以下索引单位不可混用：

| 类型 | 父子层级 | 对应 buffers |
|---|---|---|
| Point | Feature → Point | geometry_offsets, coordinates |
| MultiPoint | Feature → Point | geometry_offsets, coordinates |
| LineString | Feature → ArcRef | geometry_offsets, arc_refs |
| MultiLineString | Feature → Line → ArcRef | geometry_offsets, part_offsets, arc_refs |
| Polygon | Feature → Ring → ArcRef | geometry_offsets, ring_offsets, arc_refs |
| MultiPolygon | Feature → Polygon → Ring → ArcRef | geometry_offsets, polygon_offsets, ring_offsets, arc_refs |

Point/MultiPoint 的 offset 单位为 **点数**，实际 scalar 起点为 pointIndex × dimensions。Point 一行区间长度为 0 或 1。Point坐标同样是packed fixed64绝对位模式（字段3），不做浮点Delta。

LineString 非空时必须至少两点。Polygon 非空环拼接后至少四个位置，首尾数值一致（包括正负零等价，但两端各自位模式仍原样保存）；第一环为外环，其余为内环。环角色由顺序决定，不通过方向推断。参考实现保留环起点和方向，不自动执行 RFC 7946 winding 规范化或 OGC 全几何有效性修复。

MultiLineString 可包含 EMPTY 子线，MultiPolygon 可包含 EMPTY 子面。MultiPoint 不支持空 Point 子项（只有整个 MultiPoint EMPTY），导入时明确拒绝无法表达的输入。

## 5. NULL、EMPTY 与 bitmap

Layer.geometry_validity：1 为非 NULL，0 为 NULL。NULL 行的最外层 offset 区间 MUST 为空。EMPTY Geometry 是 validity=1 且最外层区间为空；不可与 NULL 合并。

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

Chunk.StringTable.values[0] MUST 为 ""，不是 NULL 哨兵。字符串为合法 UTF-8。图层名、列名、字符串值和字符串 ID 引用同一 Chunk 字典。metadata 与全局 schema 的名称直接为字符串，不引用 Chunk 字典。

PropertyColumn 的名称和类型 MUST 与全局 PropertySchema 一致。每列只允许对应类型的一个 value buffer，长度 MUST 为该块 Layer.feature_count；其他 value buffers MUST 为空。属性列名称不得重复，列集合必须与 schema 一致。

Wire 类型：BOOL、INT32、UINT32、INT64、UINT64、FLOAT32、FLOAT64、STRING、TIMESTAMP_MILLIS。时间戳为 Unix epoch 毫秒，不携带时区名称。浮点属性必须有限。

高级自动推断默认生成 BOOL、INT64、UINT64、FLOAT64、STRING；低层 Protobuf API可表达全部 wire 类型。全局扫描时 NULL 不决定类型，全 NULL 字段使用 STRING。安全范围内的整数/浮点混合可提升 FLOAT64，超过 2^53 的整数与浮点混合直接拒绝，避免静默丢失精度。超过 64 位的整数及任意精度 DECIMAL 应由应用明确转为字符串。

IdColumn 支持无外部 ID、UINT64、STRING、INT64。显式 ID 使用 validity 表达缺失；NULL ID 与缺失 ID 都映射为无外部 ID。无 ID 模式不会向 GeoJSON 伪造 id=0,1,2；内部地址可使用 `(layer_id,row_start+local_row)`。外部 ID 的唯一性不是格式强制条件。

JSON 模型使用非负 Unsigned / 负数 Signed 的规范表示；不是所有语言内部 signed/unsigned 标记都能经 JSON 保留。JS 调用方必须用 BigInt 或十进制字符串处理超出 2^53-1 的整数；不能用 Number 假装无损。

### 6.1 高层数据集保真

`Dataset.schemas` 按图层名称保存 `LayerDefinition { id_type, properties }`，`Dataset.metadata` 承接文件中的自定义元数据。解码器 MUST 将已有 Schema 作为显式定义保留；重新编码只重算图层编号、行数和块范围，不从属性值重新猜测已声明类型。全 NULL 列、零行图层、TIMESTAMP_MILLIS 和 FLOAT32 均遵守此规则。

没有显式 Schema 的输入才执行推断。增加或改变属性字段时，调用方应更新 Schema，或显式删除对应定义后重新推断。显式定义中的未知类型、非法 ID、与要素不匹配的属性或未声明列均拒绝。

高层 JSON 属性的 Float64 转换要求原始十进制值与转换后最短十进制表示在规范化后相同；尾随零和指数写法允许不同。`0.1` 可以按常规 Float64 交换，额外有效位会被静默舍去的十进制数必须报错，而不是自动近似。这个规则不是任意精度 DECIMAL wire 类型；任意精度业务量应显式使用字符串。显式 FLOAT32 列只接受可精确回写的 Float32 值或其往返文本表示，拒绝溢出。

## 7. BoundingBox

BBox保存源CRS中的有限f64 min/max（protobuf double字段3/4，旧字段1/2保留），长度为dimensions且min≤max。不减原点、不缩放，不要求extent相减能由f64表示。BBox是派生索引，其零符号不替代或修改几何坐标位模式。Layer BBox 包含实际几何；Chunk 包含其 Layer；Dataset 包含全部 Chunk。允许保守范围，不要求最紧 bbox。完全无非空几何时可不提供 BBox；bbox 不是 NULL/EMPTY 的替代标记。

ChunkIndex 的 bbox MUST 与 Chunk.bbox 一致。读取并解码块时验证包含关系。CRC 不提供真实性，空间查询不会在跳过块之前读取并证明其 bbox；面向不可信生产方的完整证明需要先 validate 全文件或验证外部签名。

## 8. 固定文件头：16 bytes

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TOPB |
| 4 | 1 | major=0 |
| 5 | 1 | minor=2 |
| 6 | 2 | flags=1：当前强制 CRC profile |
| 8 | 4 | DatasetMetadata protobuf 长度 |
| 12 | 4 | Metadata 原始字节的 CRC32C |

后接恰好 metadata_length 字节，不加额外 protobuf 顶层 length prefix，不压缩。

## 9. Chunk Frame：32-byte header + payload

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TCHK |
| 4 | 1 | codec：0 none，1 gzip，2 Brotli，3 Zstd |
| 5 | 1 | flags=1 |
| 6 | 2 | reserved=0 |
| 8 | 8 | 解压后的 protobuf 长度 |
| 16 | 8 | payload 存储长度 |
| 24 | 4 | 解压后的原始 protobuf CRC32C |
| 28 | 4 | reserved=0 |

压缩只作用于当前 Chunk 的 protobuf。每个 Chunk 都是完整独立压缩流，不依赖外部压缩字典。NONE 模式两种长度 MUST 相等。解压实际输出必须与声明长度完全相等，限制检查先于按声明分配。

CRC32C 使用 Castagnoli 标准结果；"123456789" 的结果为 0xe3069283。**结果0也是有效校验值，不代表未提供校验。** Metadata、Chunk、Index 三处校验均必须验证。CRC 不提供抗恶意篡改能力。

## 10. Index 与 Footer

所有 Chunk 紧邻排列，其后为未压缩的 ChunkIndex protobuf，再后为24字节 Footer。

Index entry 的 offset 为 TCHK header 文件绝对起点，length 为32+stored payload length。entries 按物理文件顺序排列，范围 MUST 连续、无重叠、无空洞，不得跨入 Index/Footer；没有被索引的 Chunk 字节无效。

| Footer offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TEND |
| 4 | 8 | index offset |
| 12 | 8 | index length |
| 20 | 4 | index protobuf CRC32C |

必须满足 `index_offset + index_length = file_length - 24`，使用 checked arithmetic。文件不得追加未解释尾随数据。

当前 Index 是线性 Chunk bbox 表，并非 RTree。查询时间 O(Chunk 数量)。每个块可通过 `Read+Seek` 单独读取；传输适配器可以把 Seek 映射为 HTTP Range，但此仓库未实现 HTTP 客户端。

## 11. 校验和兼容

Reader::open 校验头尾、版本、元数据、索引范围与 CRC。Reader::read_chunk 进一步校验 Chunk framing、解压大小、CRC、引用、offset、属性、NULL 和几何拼接。Reader::validate 逐块读取并检查全局行数与顺序。

`read_chunk_proto` 只返回经 framing/CRC/预检的 Protobuf buffers；调用者必须再执行 codec::decode_chunk 才能信任几何结构。不要绕过高层接口去索引不可信 buffer。

0.2 reader 严格接受 major=0/minor=2，拒绝未知 flags、codec、非零 reserved。未知普通 protobuf fields 可以跳过；废弃 group wire type 被拒绝。未知字段本身不能被用于偷渡会改变语义的 required feature。

0.2拒绝读取0.1量化文件并给出重新导出的提示。已丢失的源坐标精度无法从0.1文件恢复；必须从源WKB/EWKB/PostGIS重新导出，不能只修改版本字节声称无损。

编码不要求不同编译器产生完全相同的文件；Arc 划分、字典顺序、Chunk 策略和压缩库可影响字节。Golden vectors 覆盖具体 profile，不等于通用 canonical encoding。

### 11.1 资源限制与批次写出

`max_coordinates` 在单个 Chunk 内统计 Arc 表以及所有 Point/MultiPoint buffer 的坐标点合计。共享 Arc 展开后的有序坐标另外受 `max_expanded_coordinates` 约束。字符串/属性展开估算和几何展开估算都计入 `max_decoded_bytes`。

参考 `write_chunk` 在输出本块任何字节之前执行解码结构和展开预算校验；`write_batch` 仅对可恢复的 `BudgetExceeded` 做二分拆批，保持要素顺序、完整几何和图层行范围。一个要素仍超限时返回错误。实际 I/O 或结构错误不会被误当作拆批条件。发生写入错误后调用方必须放弃未完成 Writer。

整文件 `read_all` 仍另行累计总物化预算；多个可独立解码的块不意味着其总和允许一次性驻留内存。流式消费者使用 `for_each_feature`。以上是预算和保守估算，不构成操作系统硬性 RSS 上限。

## 12. Schema 与参考资料

完整可编译 schema 为仓库 `proto/topobuf.proto`。构建时生成 Rust bindings；本文件不复制一份易漂移的第二 schema。

参考模型与编码定义：
- TopoJSON specification: https://github.com/topojson/topojson-specification
- Rust f64 to_bits/from_bits: https://doc.rust-lang.org/std/primitive.f64.html
- Protobuf wire format: https://protobuf.dev/programming-guides/encoding/
- WKB / EWKB / ISO WKB: https://libgeos.org/specifications/wkb/
- PostGIS EWKB: https://postgis.net/docs/ST_AsEWKB.html

TopoBuf 是新的封装，不是 Geobuf、TopoJSON 或 Protobuf 原始文件的兼容替代；必须由专用 reader 解码。
