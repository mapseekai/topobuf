# TopoBuf 0.2 Wire Format

扩展名 `.topobuf`，wire 版本 `0.2`，crate 版本 `0.3.0-alpha.1`。本文与 `crates/topobuf/proto/topobuf.proto` 共同定义当前参考实现，相对早期设计草案的修正见 [CHANGELOG](../CHANGELOG.md)。

文中的 MUST 表示必须，SHOULD 表示推荐。遇到描述与 schema 不一致的情况，以源码核对后的规范为准，解码器不得自行猜测。

## 1. 逻辑模型

```
DatasetMetadata (CRS / dimensions / FLOAT64_BITS / global layer schemas)
  Chunk 0 (dictionary + arcs + layer row batches)
  Chunk 1 (dictionary + arcs + layer row batches)
  ...
ChunkIndex
```

整个 Dataset 共用同一个 CRS、统一的 XY 或 XYZ 维度，以及强制的 `FLOAT64_BITS` 坐标编码。每个 Chunk 自带字符串字典和 Arc 表，内部引用 MUST 落在当前 Chunk 内，因此每个块都可以单独解码。

同一个逻辑 Layer 拥有固定的名称、几何类型、ID 类型和属性 Schema。`Metadata.layers` 中 `LayerSchema.id` MUST 等于数组下标，图层名称 MUST 唯一。Chunk 中 Layer 的 `layer_id` 指向全局 schema，`row_start` 表示该 Layer 的全局起始行号。

按文件顺序排列时，同一个 Layer 的行批次 MUST 连续且互不重叠，所有批次的行数之和 MUST 等于 Metadata 中的 `feature_count`。单个 Chunk 内同一个 Layer 最多出现一次。Chunk ID 在文件内 MUST 唯一，参考 writer 会生成从 0 开始的连续 ID。

## 2. 数值、字节序与坐标轴

容器的固定字段统一使用 little-endian。Protobuf `fixed64` 为 8 字节小端字。本格式把原始 `f64::to_bits()` 得到的 uint64 位模式写入 packed `fixed64`，解码时再用 `from_bits` 还原。

**所有受支持的有限 XY 和 XYZ 坐标 MUST 逐位无损。** 输入与输出的对应维度必须满足：

```rust
assert_eq!(source_coordinate.to_bits(), decoded_coordinate.to_bits());
```

无损验收以 64 位位模式完全一致为准。编码 MUST 保留 `+0.0`、`-0.0`、次正规数、相邻可表示值，以及有限 `f64` 的全部尾数。哪怕只差 1 ULP 的两个坐标，也必须各自保留原位模式。

`DatasetMetadata.coordinate_encoding` MUST 为 `FLOAT64_BITS=1`。字段编号 3 标记为 reserved，不得复用。合法的 0.2 文件直接用 `FLOAT64_BITS` 保存坐标。

```text
encode: f64 -> to_bits() -> u64 -> packed fixed64
decode: fixed64 -> u64 -> from_bits() -> f64
```

权威坐标 MUST 保存为原始 64 位字，读写都走位模式转换，拓扑判等也直接比较这些位模式。NONE、Gzip、Brotli 和 Zstd 只压缩编码后的字节流，解压后还原相同的字节，不破坏坐标的位级无损要求。

坐标顺序为 `x,y[,z]`。EPSG:4326 固定按经度、纬度存放。XYZ 的第三轴原样保存输入值，垂直基准由源数据和应用自行解释。CRS 只能选非零 EPSG、非空 WKT 或未知三者之一，设置 CRS 标识不会修改坐标值。

普通坐标 MUST 是有限的 Float64。WKB `POINT EMPTY` 的全 NaN 哨兵按 EMPTY 语义保存，NULL 则通过独立的有效性位图表达。维度与几何类型约束见第 4 节。

本文只保证**有序几何坐标序列的位级无损**。外层封装的字节序、EWKB 头或 SRID 的冗余写法、JSON 空白与指数形式、以及 TopoJSON 的 Arc 编号都可以按输出规则规范化，但坐标的 64 位位模式、重复次数、环起点和方向 MUST 原样保留。

### 2.1 CRS 定义与来源标识

0.2.1 在 `Crs` 中新增了三个可选字段，沿用原有文件头版本、字段编号和坐标存储格式：

| 字段 | 编号 | 含义 |
|---|---:|---|
| `epsg` | 1 | 已确认的 EPSG 编号，0 表示未提供 |
| `wkt` | 2 | 非 EPSG 或自定义 CRS 定义，当前与 `epsg` 二选一 |
| `source_srid` | 3 | 可选的源数据库 SRID，与 EPSG 独立 |
| `authority` | 4 | 权威机构名称 |
| `authority_code` | 5 | 对应机构的代码字符串 |

`source_srid` 记录源数据库标识，`epsg` 记录已确认的权威编号，两者互不替代。`authority` 与 `authority_code` MUST 同时非空或同时缺省。若同时给出 EPSG 和 authority，两者 MUST 一致。CRS 未知时仍可单独保留 `source_srid`。导出 EWKB 时优先写回 `source_srid`，没有则使用已知的 EPSG。

0.2.1 及更高版本的 reader 可以直接读取早期 wire 0.2 文件。若重新写出时需要保留新增的 CRS 来源字段，必须使用支持这些字段的 reader。历史 0.1 文件迁移时应从原始 WKB、EWKB 或 PostGIS 重新导出。

## 3. Arc 表与方向

`ArcTable.offsets` 是**标量坐标偏移**。对于 N 条 Arc，`offsets` 长度为 `N+1`，首值为 0，尾值等于 `coordinates.len()`，单调不减，且每个值都 MUST 与 `dimensions` 对齐。每条 Arc 至少包含 2 个点。

`ArcTable.coordinates` 的每个元素都是绝对坐标的 64 位位模式，存放于字段 3（packed `fixed64`）。旧字段 2 保持 reserved 状态。

```text
Arc0: [100.0,200.0], [110.0,200.0], [110.0,210.0]
Arc1: [110.0,210.0], [120.0,210.0]
offsets: [0,6,10]
coordinates: bits([100,200,110,200,110,210,110,210,120,210])

bits(+0.0) = 0x0000000000000000
bits(-0.0) = 0x8000000000000000
bits(0.1)  = 0x3fb999999999999a
```

Arc 引用编码如下：

```text
ref = 2 * arc_id + reversed
arc_id = ref >> 1
reversed = (ref & 1) != 0
```

`ref` 是 `uint32`，因此 `arc_id` 最大为 `2^31 - 1`，且必须小于实际 Arc 数。在 JavaScript 中编码时，应先校验范围，再用算术运算或显式无符号转换生成 `uint32` 引用。

反向引用会按完整坐标元组逆序，但每个元组内部仍保持 X、Y、Z 顺序。多条 Arc 拼接时，相邻端点的位模式 MUST 完全一致，第二条及后续 Arc 只去掉分段引入的那个重复首点。原始路径本身带有的连续重复顶点 MUST 保留。若端点位模式不匹配，解码直接返回结构错误。

规范允许在已有顶点处切分 Arc。格式校验只确保引用合法、共享一致、有序坐标能准确恢复。实际复用率取决于输入顶点与分块方式，业务网络关系由应用层单独建模。

## 4. Geometry buffers

所有 offset 数组都采用前缀和，N 个父元素对应 `N+1` 个 offset，首值为 0，单调不减，尾值严格等于子元素总数。各几何类型按以下层级索引：

| 类型 | 父子层级 | 对应 buffers |
|---|---|---|
| Point | Feature 到 Point | `geometry_offsets`, `coordinates` |
| MultiPoint | Feature 到 Point | `geometry_offsets`, `coordinates` |
| LineString | Feature 到 ArcRef | `geometry_offsets`, `arc_refs` |
| MultiLineString | Feature 到 Line 到 ArcRef | `geometry_offsets`, `part_offsets`, `arc_refs` |
| Polygon | Feature 到 Ring 到 ArcRef | `geometry_offsets`, `ring_offsets`, `arc_refs` |
| MultiPolygon | Feature 到 Polygon 到 Ring 到 ArcRef | `geometry_offsets`, `polygon_offsets`, `ring_offsets`, `arc_refs` |

Point 与 MultiPoint 的 offset 单位是**点数**，实际标量起始位置为 `pointIndex * dimensions`。单个 Point 的区间长度只能是 0 或 1。Point 坐标同样是 packed `fixed64` 绝对位模式（字段 3）。

非空 LineString 至少包含 2 个点。非空 Polygon 环拼接后至少包含 4 个位置，首尾数值必须相等（允许 `+0.0` 和 `-0.0` 视为相等，但两端各自的位模式仍原样保留）。第一环是外环，其余是内环，环角色完全由顺序决定。参考实现不改写环起点与方向，几何清洗和显示规范化由应用按需处理。

MultiLineString 可以包含 EMPTY 子线，MultiPolygon 可以包含 EMPTY 子面。MultiPoint 的每个子项都是有限坐标点，整个 MultiPoint 为空时用最外层空区间表示。

## 5. NULL、EMPTY 与位图

`Layer.geometry_validity` 中 1 表示非 NULL，0 表示 NULL。NULL 行的最外层 offset 区间 MUST 为空。EMPTY 几何则是 `validity=1` 且最外层区间为空，两者分开编码。

位图按 LSB-first 排列，第 `i` 行对应 `bitmap[i/8] & (1 << (i%8))`。空字节数组表示全部为 1。非空位图的长度 MUST 等于 `ceil(N/8)`，最后一个字节中未使用的高位 MUST 为 0。

每个属性列带 `presence` 和 `validity` 两个位图：

| presence | validity | 含义 |
|---|---|---|
| 0 | 0 | 不存在该 JSON 属性键 |
| 1 | 0 | 属性键存在，值为 NULL |
| 1 | 1 | 属性键存在，从值列读取 |
| 0 | 1 | 非法 |

NULL 行与缺失行依然占值数组的一个槽位。这些槽位 SHOULD 填该类型的零值，解码时会忽略它们。目前的严格预算预检要求所有字符串槽位都是合法字典索引，编码器统一写入索引 0。

## 6. 字典、属性 Schema 和 ID

`Chunk.StringTable.values[0]` MUST 为空字符串 `""`，NULL 由位图表达。所有字符串 MUST 是合法 UTF-8。图层名、列名、字符串属性值和字符串 ID 共用同一个 Chunk 字典。Metadata 和全局 Schema 中的名称直接内联保存。

`PropertyColumn` 的名称和类型 MUST 与全局 `PropertySchema` 一致。每列只能填写对应类型的一个 value buffer，长度 MUST 等于当前 Chunk 的 `Layer.feature_count`，其余 value buffer MUST 为空。列名 MUST 唯一，列集合 MUST 与 Schema 完全一致。

Wire 支持的类型有 `BOOL`、`INT32`、`UINT32`、`INT64`、`UINT64`、`FLOAT32`、`FLOAT64`、`STRING` 和 `TIMESTAMP_MILLIS`。时间戳单位为 Unix epoch 毫秒，时区由应用层约定。浮点属性值必须是有限数。

高层自动推断默认生成 `BOOL`、`INT64`、`UINT64`、`FLOAT64`、`STRING`，低层 Protobuf API 可直接写入全部 wire 类型。全局推断只依据非 NULL 值确定类型，全 NULL 且没有显式 Schema 的列归为 `STRING`。整数与浮点混用时会先检查 `2^53` 安全精度条件，通过后提升为 `FLOAT64`。超过 64 位的整数和任意精度 DECIMAL 应由应用显式转为字符串。

`IdColumn` 支持无外部 ID、`UINT64`、`STRING`、`INT64`。显式 ID 用 `validity` 位图表达缺失，NULL ID 和缺失 ID 都映射为无外部 ID。无外部 ID 模式不会伪造 ID，内部地址由 `(layer_id, row_start + local_row)` 唯一确定。外部 ID 允许重复，唯一性由业务层保证。

JSON 模型以非负 Unsigned 和负数 Signed 规范表示整数。JavaScript 调用方 MUST 用 `BigInt` 或十进制字符串处理超出 `2^53 - 1` 的整数，物理字段类型保存在显式 Schema 中。

### 6.1 高层数据集保真

`Dataset.schemas` 按图层名保存 `LayerDefinition { id_type, properties }`，`Dataset.metadata` 保存自定义元数据。解码器 MUST 原样保留已有 Schema。重新编码时只重算图层编号、行数和块范围，不改动声明的属性类型。全 NULL 列、零行图层、`TIMESTAMP_MILLIS` 和 `FLOAT32` 都遵守这一规则。

没有显式 Schema 时执行全局推断。调用方增改属性字段时，应同步更新 Schema，或删掉对应定义后触发重新推断。显式定义中的未知类型、非法 ID、与要素不匹配的属性以及未声明列都会被拒绝。

高层 JSON 属性转为 `FLOAT64` 时，原十进制数与转换后的最短十进制表示在规范化后必须相同，只允许尾随零和指数写法不同。例如 `0.1` 可正常交换，会丢失额外有效位的十进制数则直接报精度错误。任意精度数值应存为十进制字符串。显式 `FLOAT32` 列只接受能无损回写为 Float32 的值或对应的往返文本，并拒绝溢出。

## 7. BoundingBox

BBox 保存源 CRS 下的有限 `f64` 最小值与最大值（Protobuf double 字段 3 和 4，旧字段 1 和 2 保留），长度等于 `dimensions`，满足 `min <= max`。各坐标轴上下界分别校验。BBox 只是派生目录，几何坐标自身的正负零符号独立保留。Layer BBox 覆盖该层所有几何，Chunk BBox 覆盖其内所有 Layer，Dataset BBox 覆盖全部 Chunk。允许范围偏保守，全空几何可以省略 BBox。NULL 与 EMPTY 始终通过位图和 offsets 识别。

`ChunkIndex` 中的 bbox MUST 与对应 `Chunk.bbox` 一致。读取并解码 Chunk 时会检查包含关系。CRC32C 只检字节损坏，不防篡改。需要验证全部 BBox 包含关系时请运行全文件 `validate`，来源可信性由外部签名或鉴权保证。

## 8. 固定文件头（16 字节）

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII `TOPB` |
| 4 | 1 | `major=0` |
| 5 | 1 | `minor=2` |
| 6 | 2 | `flags=1`（强制 CRC profile） |
| 8 | 4 | `DatasetMetadata` protobuf 长度 |
| 12 | 4 | Metadata 原始字节的 CRC32C |

文件头后紧跟恰好 `metadata_length` 字节的原始 Metadata Protobuf。

## 9. Chunk Frame（32 字节头加负载）

| Offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII `TCHK` |
| 4 | 1 | `codec`（0 为 none，1 为 gzip，2 为 Brotli，3 为 Zstd，4 为 ShuffleZstd 可选扩展） |
| 5 | 1 | `flags=1` |
| 6 | 2 | `reserved=0` |
| 8 | 8 | 解压后的 protobuf 长度 |
| 16 | 8 | 存储负载长度 |
| 24 | 4 | 解压后的原始 protobuf CRC32C |
| 28 | 4 | `reserved=0` |

压缩只作用于单个 Chunk 的 Protobuf，每个 Chunk 都是独立的完整压缩流，不共享外部压缩字典。NONE 模式下两个长度字段 MUST 相等。解压出的实际字节数必须与声明长度完全一致，且上限检查必须在按声明长度分配内存之前执行。

CRC32C 采用 Castagnoli 标准，`"123456789"` 的校验值为 `0xe3069283`。**校验结果 0 也是合法值，必须照常比对。** Metadata、Chunk 和 Index 三处 CRC 全部必选。

### 9.1 ShuffleZstd 可逆压缩扩展

帧 codec 4 会先对序列化后的 Chunk 做字节重排，再用 Zstd 压缩。重排只处理下面三条字段路径下 wire type 为 2 的 packed `fixed64` 字段，每次出现单独处理，且字段字节长度必须是 8 的倍数。

- `Chunk.arcs.coordinates`（字段路径 4.3）
- `Chunk.layers.points.coordinates`（字段路径 5.10.3）
- `Chunk.layers.multipoints.coordinates`（字段路径 5.11.3）

从每个字段的第一个数据字节开始，每 1024 个标量分为一组，最后一组按实际剩余标量数处理。设组内标量数为 `N`，编码时令 `out[j*N+i] = in[8*i+j]`（其中 `0 <= i < N`、`0 <= j < 8`）。标签、长度、包围盒和属性等其余字节原样保留。解码时先解压，再执行逆置换。原始长度和 CRC32C 都按**重排前**的 Chunk Protobuf 计算，坐标本身依然是 `FLOAT64_BITS`。

写入策略 `auto-zstd` 会对同一块同时尝试 codec 3 和 codec 4，挑出更短的帧（一样长时取 codec 3）。这个策略不占 wire 编号，同一个文件可以混用两种帧。

文件头和块目录依然遵守 wire 0.2。旧读取器遇到 codec 4 帧会因未知 codec 报错。若需要兼容 0.2.2 读取器，请继续使用默认 Zstd。

## 10. Index 与 Footer

Rust Reader 和浏览器 SDK 首次做空间查询时，会按目录顺序在内存构建索引，每 16 个连续块合并为一个 XY 包围盒，再递归合并直到顶层最多剩 16 个节点。没有范围的块不参与合并。查询按文件顺序返回与视口相交的候选块，调用方仍需在块内按要素精确筛选。文件本身只存扁平目录，不存树节点。

高层写入器默认使用 `spatial` 模式。它按所有图层要素的 XY 包围盒中心范围，为每轴算出 16 位排序键，X 占偶数位、Y 占奇数位。Morton 键相同时再按图层编号和图层内输入顺序排列，NULL 与 EMPTY 排在最后。`layer` 模式对每个图层单独算范围并排序，`sequential` 模式则直接保留图层内的输入顺序。后两种模式都会在切换图层时另起一个新块。

写入器按要素数和坐标数切块，超过编码预算时还会继续拆分。每块内按图层组织行批次，共用一张 Arc 表。只有落在同一块内且坐标位模式完全一致的路径片段才会共享（允许方向相反）。分块不会裁切几何。排序键不写入坐标，显式 ID 和属性随要素一起移动，隐式行号按新顺序重新分配。分块策略不写入文件，底层 `Writer::write_chunk` 仍由调用方自己决定怎么切块。

所有 Chunk 紧挨着排列，后面跟着未压缩的 `ChunkIndex` protobuf，最后是 24 字节 Footer。

每个 Index entry 的 `offset` 是 `TCHK` 文件头的绝对字节偏移，`length` 等于 `32 + stored payload length`。entries 按物理顺序排列，MUST 连续覆盖所有 Chunk frame，没有空洞也不重叠，最后一条刚好贴着 Index 起点。

| Footer offset | Size | 含义 |
|---:|---:|---|
| 0 | 4 | ASCII `TEND` |
| 4 | 8 | index offset |
| 12 | 8 | index length |
| 20 | 4 | index protobuf CRC32C |

必须满足 `index_offset + index_length = file_length - 24`，计算时使用 checked arithmetic。Footer 固定位于文件最后 24 字节。

磁盘目录按文件顺序记录各块包围盒。首次查询构建内存索引的时间复杂度为 `O(N)`（N 为块数），之后可跳过不相交的子树，但最坏情况仍需扫描全部块。原生 Reader 通过 `Read + Seek` 跳读单块，浏览器 SDK 则把偏移映射为 HTTP Range 或 `Blob.slice`。

## 11. 校验与兼容

`Reader::open` 校验文件头尾、版本、元数据、索引范围和 CRC。`Reader::read_chunk` 进一步校验 Chunk framing、解压大小、CRC、引用、offset、属性、NULL 与几何拼接。`Reader::validate` 逐块读取，并核对全局行数和顺序。

`read_chunk_proto` 只返回通过 framing、CRC 和预检的 Protobuf buffers。调用方必须再执行 `codec::decode_chunk`，才能采信里面的几何结构。业务代码应使用经过完整结构校验的高层接口或列式视图。

0.2 reader 只接受 `major=0`、`minor=2`、`flags=1`、第 9 节列出的 codec 以及 `reserved=0`。新增的普通 Protobuf 字段可以按 wire 类型跳过。协议扩展必须保持已有字段含义不变，改变核心语义时应升级格式版本。合法的 wire 类型由解析器严格检查。

从 0.1 文件迁移到 wire 0.2 时，MUST 从原始 WKB、EWKB 或 PostGIS 数据重新导出，生成使用 `FLOAT64_BITS` 编码的新文件。

格式验收以解码后的坐标、结构和属性语义为准。Arc 划分、字典顺序、Chunk 策略和压缩库差异都可能改变输出字节。Golden vectors 只针对其指定的 profile 做逐字节比对。

### 11.1 资源限制与批次写出

`max_coordinates` 统计单个 Chunk 内 Arc 表与所有 Point、MultiPoint buffer 的坐标点总数。共享 Arc 展开后的有序坐标另受 `max_expanded_coordinates` 限制。字符串与属性展开估算、几何展开估算都计入 `max_decoded_bytes`。

参考实现中，`write_chunk` 在写入本块任何字节前先验证解码结构和展开预算。`write_batch` 只在遇到可恢复的 `BudgetExceeded` 时做二分拆批，维持要素顺序、完整几何与图层行范围。单个要素就超限时直接返回错误。I/O 错误和结构错误也会原样返回，一旦写入出错，调用方必须丢弃未完成的 Writer。

整文件 `read_all` 会累计整文件全量读取预算。逐块读取请使用 `for_each_feature`，每读完一块即释放内存。库只执行结构约束和保守内存估算，进程级的 RSS 和 CPU 硬限额由操作系统负责。

## 12. Schema 与参考资料

完整可编译的 schema 位于 [`crates/topobuf/proto/topobuf.proto`](../crates/topobuf/proto/topobuf.proto)，对应的 Rust 绑定已预先生成并签入 [`crates/topobuf/src/proto.rs`](../crates/topobuf/src/proto.rs)。协议字段以 `.proto` 文件为唯一来源。

参考资料：

- [TopoJSON 规范](https://github.com/topojson/topojson-specification)
- [Rust `f64` `to_bits`/`from_bits`](https://doc.rust-lang.org/std/primitive.f64.html)
- [Protobuf 编码规范](https://protobuf.dev/programming-guides/encoding/)
- [GEOS WKB / EWKB / ISO WKB](https://libgeos.org/specifications/wkb/)
- [PostGIS `ST_AsEWKB`](https://postgis.net/docs/ST_AsEWKB.html)

TopoBuf 文件需要由专用 Reader 解码，再通过转换适配器输出为其他格式。实测空间占用和转换结果见 [基准报告总览](benchmarks/README.md)。
