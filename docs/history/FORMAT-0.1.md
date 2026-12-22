# TopoBuf 0.1 格式规范（历史归档，量化有损）

> 0.1 使用量化 `sint32` 存储坐标，并非无损格式。当前 wire 0.2 规范见 [../FORMAT.md](../FORMAT.md)。

扩展名 `.topobuf`，wire 版本 `0.1`，crate 版本 `0.1.0`。本文与对应版本的 `proto/topobuf.proto` 共同定义 0.1 参考实现，相对更早设计草案的修正见 [CHANGELOG](../../CHANGELOG.md)。

文中的 MUST 表示必须，MUST NOT 表示禁止，SHOULD 表示推荐。如果描述与 schema 冲突，属于规范缺陷，解码器不得自行猜测。

## 1. 逻辑模型

```
DatasetMetadata (CRS / dimensions / transform / global layer schemas)
  Chunk 0 (dictionary + arcs + layer row batches)
  Chunk 1 (dictionary + arcs + layer row batches)
  ...
ChunkIndex
```

整个 Dataset 共用同一个 CRS、统一的 XY 或 XYZ 维度和同一个量化 Transform。每个 Chunk 自带字符串字典和 Arc 表，所有引用 MUST 落在当前 Chunk 内，禁止跨块引用。

同一个逻辑 Layer 拥有固定的名称、几何类型、ID 类型和属性 Schema。`Metadata.layers` 中 `LayerSchema.id` MUST 等于数组下标，名称 MUST 唯一。Chunk Layer 的 `layer_id` 指向全局 schema，`row_start` 表示全局起始行号。

按文件顺序排列时，同一 Layer 的行批次 MUST 连续且互不重叠，所有批次行数之和 MUST 等于 Metadata 中的 `feature_count`。单个 Chunk 内同一个 Layer 最多出现一次。Chunk ID 在文件内 MUST 唯一，参考 writer 生成从 0 开始的连续 ID。

## 2. 数值、字节序与坐标轴

容器固定字段统一为 little-endian。Protobuf 内部按 Protobuf wire encoding 存储，packed `sint32` 是 ZigZag varint，并非 `Int32Array` 的内存镜像。

坐标顺序为 `x,y[,z]`。EPSG:4326 按经度、纬度存放，不按纬度优先轴序交换。XYZ 的 Z 只是第三个数值轴，单个 EPSG 码不足以表达任意垂直基准，必要时应使用复合 CRS WKT。

CRS 可为非零 EPSG 整数、非空 WKT 或未知。0.1 profile 只允许在 EPSG 与 WKT 之间二选一。EPSG 字段 0 表示未提供，WKT 不会触发重投影。

Transform 的 `scale` 和 `translate` 长度 MUST 等于 `dimensions`（2 或 3），`scale` 必须为正且有限，`translate` 必须有限。

```text
q[d] = round((x[d] - translate[d]) / scale[d])
x[d] = q[d] * scale[d] + translate[d]
```

参考编码器的 `round` 取最近整数，半整数远离零。理想实数下每轴误差不超过 `scale/2`。受浮点表示和大坐标有效精度限制，0.1 不保证浮点逐位往返。

量化坐标和编码 Delta 都 MUST 落在 `int32` 范围内。两个 `int32` 相减仍可能溢出，编码器 MUST 单独检查差值。解码累加 MUST 使用 checked-add，禁止环绕，反量化结果必须有限。

自动量化依据每轴跨度和 `grid-size`（默认 1,000,001 个格点）计算，零跨度轴的 `scale` 默认为 1。显式传入 `scale` 会覆盖自动值，`translate` 取全局最小值。若量化导致连续重复顶点或退化环，参考编码器直接拒绝，不会悄悄删点或改几何。

## 3. Arc 表与方向

`ArcTable.offsets` 为**标量坐标偏移**。若有 N 条 Arc，`offsets` 长度为 `N+1`，首值为 0，尾值等于 `coordinates.len()`，单调不减，每个 offset 都与 `dimensions` 对齐。每条 Arc 至少 2 个点。

每条 Arc 的第一组坐标是绝对量化坐标，后续组是相对前一组的逐轴 Delta，进入下一条 Arc 时必须重置累加器。

二维示例：

```text
Arc0 real-grid points: [100,200], [110,200], [110,210]
Arc1 real-grid points: [110,210], [120,210]
offsets:    [0,6,10]
coordinates:[100,200,10,0,0,10,110,210,10,0]
```

Arc 引用：

```text
ref = 2 * arc_id + reversed
arc_id = ref >> 1
reversed = (ref & 1) != 0
```

`ref` 是 `uint32`，所以 `arc_id` 最大为 `2^31 - 1`，且必须小于实际 Arc 数。在 JavaScript 中编码时应先检查范围，再用算术运算或显式无符号转换，不能直接依赖有符号左移结果。

反向是指逆序完整坐标序列，不得直接逆序 Delta 数组。多条 Arc 拼接时相邻端点 MUST 完全相等，第二条及后续 Arc MUST 跳过首点以免重复。端点不同直接报断链，不会自动连线。

规范允许把 Arc 切分得比最大连续链更细。格式只确保引用合法与共享一致，不保证合并了所有可合并边，也不保证几何拓扑有效性或业务网络连通性。

## 4. Geometry buffers

所有 offset 都采用前缀和，N 个父元素对应 `N+1` 个 offset，首值为 0，单调不减，尾值严格等于子元素总数。各类型层级如下：

| 类型 | 父子层级 | 对应 buffers |
|---|---|---|
| Point | Feature 到 Point | `geometry_offsets`, `coordinates` |
| MultiPoint | Feature 到 Point | `geometry_offsets`, `coordinates` |
| LineString | Feature 到 ArcRef | `geometry_offsets`, `arc_refs` |
| MultiLineString | Feature 到 Line 到 ArcRef | `geometry_offsets`, `part_offsets`, `arc_refs` |
| Polygon | Feature 到 Ring 到 ArcRef | `geometry_offsets`, `ring_offsets`, `arc_refs` |
| MultiPolygon | Feature 到 Polygon 到 Ring 到 ArcRef | `geometry_offsets`, `polygon_offsets`, `ring_offsets`, `arc_refs` |

Point 与 MultiPoint 的 offset 单位是**点数**，实际标量起始位置为 `pointIndex * dimensions`。单个 Point 的区间长度为 0 或 1。Point 坐标直接存绝对量化坐标，不做跨要素 Delta。

非空 LineString 至少 2 个点。非空 Polygon 环拼接后至少 4 个位置且首尾一致，第一环为外环，其余为内环，环角色由顺序决定。参考实现保留环起点与方向，不自动做 RFC 7946 环绕规范化或 OGC 有效性修复。

MultiLineString 允许包含 EMPTY 子线，MultiPolygon 允许包含 EMPTY 子面。MultiPoint 不支持空 Point 子项，只能用最外层空区间表示整体 EMPTY，无法表达的输入会在导入时拒绝。

## 5. NULL、EMPTY 与位图

`Layer.geometry_validity` 中 1 为非 NULL，0 为 NULL。NULL 行的最外层 offset 区间 MUST 为空。EMPTY 几何则是 `validity=1` 且最外层区间为空，两者不能合并。

位图按 LSB-first 排列，第 `i` 行对应 `bitmap[i/8] & (1 << (i%8))`。空字节数组表示全 1，非空长度 MUST 等于 `ceil(N/8)`，末字节未使用的高位 MUST 为 0。

属性列包含 `presence` 和 `validity` 两个位图：

| presence | validity | 含义 |
|---|---|---|
| 0 | 0 | 不存在该 JSON 属性键 |
| 1 | 0 | 属性键存在，值为 NULL |
| 1 | 1 | 属性键存在，读取值列 |
| 0 | 1 | 非法 |

NULL 行和缺失行仍占用值数组槽位，SHOULD 填该类型零值，解码时会忽略。严格预算预检要求所有字符串槽位都是合法字典索引，编码器统一填入索引 0。

## 6. 字典、属性 Schema 和 ID

`Chunk.StringTable.values[0]` MUST 为空字符串 `""`，它不是 NULL 哨兵。所有字符串为合法 UTF-8。图层名、列名、字符串值和字符串 ID 共享同一 Chunk 字典。Metadata 与全局 Schema 中的名称直接存为字符串。

`PropertyColumn` 的名称和类型 MUST 与全局 `PropertySchema` 一致。每列只允许填对应类型的一个 value buffer，长度 MUST 等于 `Layer.feature_count`，其余 value buffer MUST 为空。列名不得重复，列集合 MUST 与 Schema 一致。

Wire 类型包括 `BOOL`、`INT32`、`UINT32`、`INT64`、`UINT64`、`FLOAT32`、`FLOAT64`、`STRING` 和 `TIMESTAMP_MILLIS`。时间戳为 Unix epoch 毫秒，不含时区名。浮点属性必须有限。

高层自动推断默认生成 `BOOL`、`INT64`、`UINT64`、`FLOAT64`、`STRING`，低层 Protobuf API 可写全部 wire 类型。全局扫描时 NULL 不参与定型，全 NULL 字段归为 `STRING`。安全范围内的整数与浮点混用可提升为 `FLOAT64`，超出 `2^53` 的整数与浮点混用直接拒绝以防丢精度。超过 64 位的整数与任意精度 DECIMAL 应由应用转为字符串。

`IdColumn` 支持无外部 ID、`UINT64`、`STRING`、`INT64`。显式 ID 用 `validity` 表示缺失，NULL ID 与缺失 ID 都映射为无外部 ID。无 ID 模式不会伪造 `id=0,1,2`，内部地址为 `(layer_id, row_start + local_row)`。格式不要求外部 ID 唯一。

JSON 模型以非负 Unsigned 和负数 Signed 表示整数。JS 调用方必须用 `BigInt` 或十进制字符串处理超出 `2^53 - 1` 的整数。

## 7. BoundingBox

BBox 保存量化坐标空间里的 `min` 和 `max`，长度等于 `dimensions`，满足 `min <= max`，且值落在 `int32` 范围内。Layer BBox 包含实际几何，Chunk 包含其 Layer，Dataset 包含全部 Chunk。允许保守范围，全空几何可以省略 BBox。

`ChunkIndex` 中的 bbox MUST 与 `Chunk.bbox` 一致，读取并解码块时会核对包含关系。CRC 不提供真实性保障，空间查询不会在跳过块之前读取并证明其 bbox。面对不可信来源时，需先运行全文件 `validate` 或校验外部签名。

## 8. 固定文件头（16 字节）

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII `TOPB` |
| 4 | 1 | `major=0` |
| 5 | 1 | `minor=1` |
| 6 | 2 | `flags=1`（强制 CRC profile） |
| 8 | 4 | `DatasetMetadata` protobuf 长度 |
| 12 | 4 | Metadata 原始字节的 CRC32C |

文件头后紧跟恰好 `metadata_length` 字节，无顶层 length prefix，且不压缩。

## 9. Chunk Frame（32 字节头加负载）

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII `TCHK` |
| 4 | 1 | `codec`（0 none，1 gzip，2 Brotli，3 Zstd） |
| 5 | 1 | `flags=1` |
| 6 | 2 | `reserved=0` |
| 8 | 8 | 解压后的 protobuf 长度 |
| 16 | 8 | payload 存储长度 |
| 24 | 4 | 解压后的原始 protobuf CRC32C |
| 28 | 4 | `reserved=0` |

压缩只作用于单个 Chunk 的 protobuf，每个 Chunk 都是独立压缩流，不依赖外部字典。NONE 模式下两个长度 MUST 相等。解压实际长度必须等于声明长度，上限检查先于按声明分配。

CRC32C 使用 Castagnoli 标准，`"123456789"` 的结果为 `0xe3069283`。**结果 0 也是有效校验值，不表示未提供校验。** Metadata、Chunk、Index 三处 CRC 全部必选。CRC 只防意外损坏，不防恶意篡改。

## 10. Index 与 Footer

所有 Chunk 紧挨排列，其后为未压缩的 `ChunkIndex` protobuf，最后是 24 字节 Footer。

Index entry 的 `offset` 为 `TCHK` 文件头的绝对偏移，`length` 为 `32 + stored payload length`。entries 按物理顺序排列，MUST 连续、无重叠、无空洞，且不越入 Index 或 Footer。未被索引的 Chunk 字节视为无效。

| Footer offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII `TEND` |
| 4 | 8 | index offset |
| 12 | 8 | index length |
| 20 | 4 | index protobuf CRC32C |

必须满足 `index_offset + index_length = file_length - 24`（使用 checked arithmetic），文件末尾不得追加多余字节。

0.1 的 Index 也是线性 Chunk bbox 表，查询时间复杂度为 `O(Chunk 数量)`。原生端支持通过 `Read + Seek` 读取单块，0.1 仓库当时尚未实现 HTTP 客户端。

## 11. 校验和兼容

`Reader::open` 校验头尾、版本、元数据、索引范围和 CRC。`Reader::read_chunk` 进一步校验 Chunk framing、解压大小、CRC、引用、offset、属性、NULL 和几何拼接。`Reader::validate` 逐块读取并检查全局行数和顺序。

`read_chunk_proto` 只返回通过 framing、CRC 和预检的 Protobuf buffers，调用者必须再执行 `codec::decode_chunk` 才能信任几何结构。

0.1 reader 只接受 `major=0`、`minor=1`，拒绝未知 flags、codec 和非零 reserved。未知普通 protobuf 字段可跳过，废弃的 group wire type 会被拒绝。

编码不要求不同编译器产出完全一致的字节流。Arc 划分、字典顺序、Chunk 策略和压缩库都会影响字节结果，Golden vectors 只覆盖其具体 profile。

## 12. Schema 与参考资料

完整可编译的 schema 在仓库 `proto/topobuf.proto` 中，构建时生成 Rust 绑定，本文不另抄第二份易漂移的副本。

参考资料：

- TopoJSON specification: https://github.com/topojson/topojson-specification
- Protobuf wire format: https://protobuf.dev/programming-guides/encoding/
- WKB / EWKB / ISO WKB: https://libgeos.org/specifications/wkb/
- PostGIS EWKB: https://postgis.net/docs/ST_AsEWKB.html

TopoBuf 是独立的封装格式，不兼容 Geobuf、TopoJSON 或原始 Protobuf 文件，必须用专用 reader 解码。
