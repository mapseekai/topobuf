# Historical 0.1 format — quantized, not lossless

# TopoBuf 0.1 Wire Format

状态：参考实现草案。扩展名 `.topobuf`；wire version `0.1`，crate version `0.1.0`。本文件与 `proto/topobuf.proto` 共同定义当前实现。与早期对话草案存在明确修正，见 CHANGELOG。

文中的 MUST 表示必须，MUST NOT 表示禁止，SHOULD 表示推荐。若结构定义与描述冲突，属于规范缺陷，不能由解码器猜测。

## 1. 逻辑模型

```
DatasetMetadata (CRS / dimensions / transform / global layer schemas)
  Chunk 0 (dictionary + arcs + layer row batches)
  Chunk 1 (dictionary + arcs + layer row batches)
  ...
ChunkIndex
```

Dataset 使用统一 CRS、统一 XY 或 XYZ 维度、统一量化 Transform。每个 Chunk 独立保存字符串字典和 Arc 表。引用 MUST 落在本 Chunk；不得跨块引用。

同一逻辑 Layer 具有稳定的名称、几何类型、ID 类型和属性 Schema。Metadata.layers 中 `LayerSchema.id` MUST 等于数组索引；名称 MUST 唯一。Chunk Layer 的 `layer_id` 指向此 schema，`row_start` 为该 Layer 的全局行起点。

在文件顺序上，同一 Layer 的行批次 MUST 连续、不重叠，所有批次行数之和 MUST 等于 Metadata 中 feature_count。一个 Chunk 内同一 Layer 至多出现一次。Chunk ID 在同一文件中 MUST 唯一；参考 writer 生成连续 0-based ID。

## 2. 数值、字节序与坐标轴

固定容器字段均为 little-endian。Protobuf 内部按 Protobuf wire encoding；packed sint32 是 ZigZag varint，不是 Int32Array 的内存镜像。

坐标采用 GIS 的 x,y[,z] 顺序。EPSG:4326 对应经度、纬度，不按权威 CRS 定义的纬度优先轴顺序交换。XYZ 的 Z 只是第三个数值轴，当前 EPSG 单码不能完整表达任意垂直基准；需要时使用合适的复合 CRS WKT。

CRS 可为：EPSG 非零整数、非空 WKT、或未知。当前 profile MUST 只选择 EPSG 与 WKT 之一，不同时提供两个无法在核心库中验证一致性的描述。EPSG 字段 0 表示未提供 EPSG；WKT 不会被当成重投影指令。

Transform 的 scale 和 translate 长度 MUST 等于 dimensions（2 或 3）；scale 必须正且有限，translate 必须有限。

```
q[d] = round((x[d] - translate[d]) / scale[d])
x[d] = q[d] * scale[d] + translate[d]
```

参考编码器 round 使用最近整数，恰好半整数时远离零。理想实数运算的误差每轴不超过 scale/2；实现还受浮点表示与大坐标有效精度影响，不保证浮点 bitwise roundtrip。

量化坐标和编码 Delta 都 MUST 在 int32 范围内。两个 int32 坐标相减仍可能溢出；编码器 MUST 单独检查差值。解码累加 MUST checked-add，不允许环绕。解量化结果必须有限。

自动量化使用每轴范围和 grid-size（默认 1,000,001 个格点），不是保留几位小数。零跨度轴 scale 默认 1。传入显式 scale 时覆盖自动 scale；translate 使用全局最小值。参考编码器拒绝量化造成的连续重复顶点或退化环，不偷偷删除节点或修复几何。

## 3. Arc 表与方向

ArcTable.offsets 为 **scalar coordinate offset**。若 N 条 Arc，offsets 长度为 N+1，首值 0，尾值 coordinates.len()，单调不减；所有 offset 必须与 dimensions 对齐。每条 Arc 至少两点。

每条 Arc 第一组坐标为绝对量化坐标，后续组为相对前一组的逐轴 Delta；进入下一 Arc 必须重置累加器。

二维例：

```
Arc0 real-grid points: [100,200], [110,200], [110,210]
Arc1 real-grid points: [110,210], [120,210]
offsets:    [0,6,10]
coordinates:[100,200,10,0,0,10,110,210,10,0]
```

Arc 引用：

```
ref = 2 * arc_id + reversed
arc_id = ref >> 1
reversed = (ref & 1) != 0
```

ref 是 uint32，因此 arc_id 最大为 2^31-1，且必须小于实际 Arc 数。JS 编码不得依赖有符号左移结果直接作为无符号值；应使用算术或显式无符号转换并先检查范围。

反向意味着逆序完整坐标序列，不得直接逆序 Delta 数组。多 Arc 拼接时，相邻端点 MUST 完全相等；第二条及以后 MUST 跳过其首点，避免重复。端点不同直接判为断链，不插入连接线。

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

Point/MultiPoint 的 offset 单位为 **点数**，实际 scalar 起点为 pointIndex × dimensions。Point 一行区间长度为 0 或 1。Point 坐标为绝对量化坐标，不做跨要素 Delta。

LineString 非空时必须至少两点。Polygon 非空环拼接后至少四个位置，首尾一致；第一环为外环，其余为内环。环角色由顺序决定，不通过方向推断。参考实现保留环起点和方向，不自动执行 RFC 7946 winding 规范化或 OGC 全几何有效性修复。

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

## 7. BoundingBox

BBox 为量化坐标空间的 min/max，长度为 dimensions，min≤max，所有值在 int32 范围。Layer BBox 包含实际几何；Chunk 包含其 Layer；Dataset 包含全部 Chunk。允许保守范围，不要求最紧 bbox。完全无非空几何时可不提供 BBox；bbox 不是 NULL/EMPTY 的替代标记。

ChunkIndex 的 bbox MUST 与 Chunk.bbox 一致。读取并解码块时验证包含关系。CRC 不提供真实性，空间查询不会在跳过块之前读取并证明其 bbox；面向不可信生产方的完整证明需要先 validate 全文件或验证外部签名。

## 8. 固定文件头：16 bytes

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII TOPB |
| 4 | 1 | major=0 |
| 5 | 1 | minor=1 |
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

0.1 reader 严格接受 major=0/minor=1，拒绝未知 flags、codec、非零 reserved。未知普通 protobuf fields 可以跳过；废弃 group wire type 被拒绝。未知字段本身不能被用于偷渡会改变语义的 required feature。

编码不要求不同编译器产生完全相同的文件；Arc 划分、字典顺序、Chunk 策略和压缩库可影响字节。Golden vectors 覆盖具体 profile，不等于通用 canonical encoding。

## 12. Schema 与参考资料

完整可编译 schema 为仓库 `proto/topobuf.proto`。构建时生成 Rust bindings；本文件不复制一份易漂移的第二 schema。

参考模型与编码定义：
- TopoJSON specification: https://github.com/topojson/topojson-specification
- Protobuf wire format: https://protobuf.dev/programming-guides/encoding/
- WKB / EWKB / ISO WKB: https://libgeos.org/specifications/wkb/
- PostGIS EWKB: https://postgis.net/docs/ST_AsEWKB.html

TopoBuf 是新的封装，不是 Geobuf、TopoJSON 或 Protobuf 原始文件的兼容替代；必须由专用 reader 解码。
