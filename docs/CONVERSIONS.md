# 转换与接入

## WKB / EWKB

WKB/EWKB 输入走专用 Rust 二进制解析器，再进入统一 Geometry / Feature 模型、原始Float64位模式与共享Arc编码，不以 GeoJSON 作为中间表示。

支持六种几何：Point、MultiPoint、LineString、MultiLineString、Polygon、MultiPolygon。支持 XY、ISO WKB XYZ（类型号+1000）、EWKB XYZ/SRID，及大小端字节序。每个子几何独立读取字节序，校验类型、维度与父级 SRID 的一致性。

标准 WKB 不带 SRID。对 WKB/EWKB，`--srid` / `srid_hint` 是源标识补充或校验；`Dataset.source_srid` 保存其结果，`Dataset.srid` 只表示明确的 EPSG。原始 EWKB 不附带数据库空间参考字典，因此不会自动猜测 EPSG。可以用 `--epsg` 或 `Dataset::set_reference` 显式指定定义。重投影必须在转换前由应用明确执行。JSON/TopoJSON 的历史 `--srid` 参数继续作为 EPSG 提示，建议新代码使用 `--epsg`。

POINT EMPTY 使用全部坐标 NaN 的 WKB 约定。部分 NaN、Infinity、错误字节序、越界长度、截断、尾随数据均拒绝。MultiPoint 中的单独 EMPTY 子点当前不能表达，明确拒绝；整个 MULTIPOINT EMPTY 支持。M/ZM、GeometryCollection、曲线、TIN 不会静默降为二维或线性几何。

TopoBuf 0.2对受支持的有限坐标保证WKB→TopoBuf→WKB逐位一致，不使用误差阈值。XY/XYZ各轴的to_bits()、重复顶点次数、路径次序均保持。选择相同字节序/方言的规范化WKB向量亦执行整字节断言；任意输入的混合子字节序、SRID冗余flag和EMPTY NaN payload不保证原样封装。

```sh
./target/release/topobuf encode input.ewkb out/data.topobuf
./target/release/topobuf decode out/data.topobuf out/first.ewkb --to ewkb --feature-index 0
./target/release/topobuf decode out/data.topobuf out/first.wkb --to wkb --feature-index 0 --big-endian
```

raw WKB/EWKB 输出一次一个几何；数据含多要素时必须选择 `--feature-index`，多层时还可加 `--layer`。NULL 不是 WKB 几何，不能用 POINT EMPTY 偷换；批量/NULL 数据请用 NDJSON。

## 批量 WKB NDJSON

0.2.1 导出的第一行是可选输入、强制输出的上下文头；它不是要素：

```json
{"type":"TopoBufContext","version":1,"dataset":{"name":"pipes","dimensions":3,"srid":null,"source_srid":910001,"wkt":"LOCAL_CS[\"grid\"]","authority":null,"metadata":{},"schemas":{},"layers":[{"name":"pipes","geometry_type":3,"features":[]}]}}
```

完整头由库生成并保存全部显式 Schema、空图层、CRS、名称和 Metadata。头只能出现一次，且必须位于要素之前；版本、冲突定义以及头内非空 features 都会被拒绝。旧的无头 NDJSON 输入仍可用，但无法恢复输入本来没有描述的空图层或字段类型。旧逐行消费者必须识别头后再处理要素。

后续一行一个要素，wkb 或 ewkb 字段为 Hex 字符串或 null：

```json
{"layer":"pipes","geometry_type":3,"srid":4326,"id":17,"wkb":"01020000000200000000000000000000000000000000000000000000000000f03f000000000000f03f","properties":{"material":"PE","diameter":110}}
```

geometry_type 对应1Point、2MultiPoint、3LineString、4MultiLineString、5Polygon、6MultiPolygon。NULL WKB 必须给出 geometry_type 或 CLI `--geometry-type`。没有属性键与键值为null可以区分。id可为64位整数/字符串；缺失表示无外部ID。JSON使用者必须避免将大整数装入JavaScript Number。

显式 layer 原样保留，同层必须类型一致；未提供 layer 时按默认名称/几何类型分层。单个源 SRID 的数据集不允许混合不同 SRID、XY/XYZ。`.ndjson` 自动识别为 WKB NDJSON；GeoJSON逐行输入需显式 `--from geojson-ndjson`。

NDJSON 输入经 Spool 做有界逐行扫描和全局统计，写入临时磁盘，再逐块编码。GeoJSON NDJSON 与普通 GeoJSON 共享 CRS 和 Schema 上下文，不再丢失 WKT。无显式 Schema 的逐行属性统一在全局推断，第一行 NULL 不固定字段类型。

NDJSON 输出通过 `Reader::for_each_feature` 逐 Chunk 进行，保留层内行序；若不同图层在源文件中交错，输出也可交错，按 layer 字段归属。元数据与索引仍需驻留内存，不保证固定 RSS。

## Rust 批量接入

`wkb::decode` 返回 `WkbGeometry { geometry, dimensions, srid }`；`wkb::to_topobuf` 用于单几何快速转换。带属性的内存数据使用 `Feature`、`Layer`、`Dataset` 后调用 `topobuf::encode`。大批量通过 `spool::Spool::push_wkb` / `push_feature` 累积磁盘记录，再 `write_to`。

Spool 错误后应放弃当前实例，不在失败行后继续当成有效导出。Spool 的 Write+Seek 存储可以是 `tempfile::tempfile()`；完整数据集的 schema、全局范围、当前批次和索引仍需内存。

## GeoJSON

支持 Geometry、Feature、FeatureCollection。混合几何类型按类型拆为同质 Layer；GeometryCollection 不自动展平。未带扩展 CRS 的标准 GeoJSON 输入解释为经纬度 EPSG:4326。

输出默认要求数据 SRID=4326且无其他WKT；否则报错，避免给投影坐标贴上标准GeoJSON含义。`--allow-native-json` 输出带 `topobuf:srid` / `topobuf:wkt` 的 GeoJSON-shaped 数据，不声称符合RFC7946。

GeoJSON 与 TopoJSON 使用统一扩展：`topobuf:dimensions`、`topobuf:name`、`topobuf:layers`、`topobuf:schemas`、`topobuf:metadata`、`topobuf:reference`，以及 Feature 的 `topobuf:layer`、`topobuf:geometryType`。全部为空时也保留 XYZ 和图层顺序。其他外来成员不保证保留。缺失/NULL 的整个 properties 对象归一化为{}；单个键的缺失/NULL保持区别。仅知道 NULL 而缺少唯一类型信息时，显式报错而不猜成 Point。

EMPTY Point输出coordinates=[]是本实现的交换约定，下游通用工具可能不接受。环方向保留，不隐式规范化为RFC7946方向。逐条输入中全NULL且无类型hint的几何不能恢复原始类型；应显式提供类型。

## TopoJSON

支持命名objects、量化或未量化arcs、正向与负向引用。TopoJSON负引用对应位取反索引，不是简单abs(index)。XY使用TopoJSON的Transform及Delta；第三维Z保持额外坐标的绝对值语义，不套用XY累加。

顶层对象的GeometryCollection作为一个Layer的要素集合。嵌套GeometryCollection和带需保留的集合级id/properties目前拒绝，以免改变结构语义。

TopoJSON导出使用无Transform的绝对Float64坐标，不重新量化；经本库JSON序列化再解析的有限f64也有逐位回归测试。已量化TopoJSON只能提供它经原有Transform解出的值，不能恢复输入之前已丢失的精度。

TopoJSON导出会组装全局Topology并重新分配Arc和字典，不承诺原始Arc编号或字节一致。此路线会物化完整选择集并受总预算限制；大数据传输优先输出TopoBuf Chunk。

JSON无损契约从解析后的f64开始，不等价于无限精度十进制文本或原始JSON字节保真。其他工具自行转成f32或舍入时超出TopoBuf的契约。

## PostGIS

表/视图模式自动检查列并安全引用标识符；SQL模式要求结果包含：

| 字段 | PostgreSQL类型 | 含义 |
|---|---|---|
| wkb | bytea | ST_AsEWKB(geom)，可NULL |
| id | json/jsonb，可选 | to_jsonb(gid) |
| properties | json/jsonb，可选 | 标量属性对象 |

```sql
SELECT ST_AsEWKB(geom) AS wkb,
       to_jsonb(gid) AS id,
       jsonb_build_object('name', name, 'amount', amount::text) AS properties
FROM public.parcels
ORDER BY gid;
```

表模式递归解析 PostgreSQL Domain 的基础类型，包括多层 NUMERIC Domain，再将 NUMERIC/MONEY 明确转换为字符串。普通整型、布尔、Float32/64、文本、UUID、日期时间和枚举有明确的输出 Schema；日期等仍是字符串表示，不声称完整保留数据库类型修饰或约束。数组、嵌套 JSON、不支持的属性/ID类型通过表模式导出时明确报错，需使用 SQL 显式转换。SQL 模式高精度 JSON 数字也会检查并拒绝静默 Float64 舍入。

读取采用只读REPEATABLE READ事务、prepare/bind/query_portal分批游标，不是已实现COPY BINARY。数据存入有磁盘预算的临时文件，结束快照后再做CPU密集的拓扑编码。默认batch-size=1000、statement timeout=300000ms；快照期间可能影响数据库VACUUM，应在业务环境评估。

TLS默认Require且验证证书/主机；不会自动降级明文，不关闭证书验证。`--allow-plaintext`只在明确许可的环境使用。密码从环境变量读取，避免DSN出现在脚本/仓库。SQL文件由调用方提供，只读事务和单语句prepare是防误写措施，不是任意SQL沙箱。

类型明确的表/视图从列类型和 PostGIS geometry typmod 建立 Schema，因此零行及全 NULL 的 PointZ 等仍保留维度、图层和属性类型。通用 geometry 列没有具体 typmod 时仍需要类型/维度提示；任意 SELECT 无法凭零行推断业务 Schema。

数据库 SRID 经 `spatial_ref_sys` 查询得到真实 authority/code 或 WKT，并与 source_srid 一同保存；例如 source_srid=910001、epsg=4326 可以同时存在。还原 EWKB 优先写回源 SRID。只有源编号但缺少定义时不会冒充同号 EPSG。数据库回写及 PostGIS Topology.edge_data 直接映射尚未实现。

参考：PostGIS ST_AsEWKB https://postgis.net/docs/ST_AsEWKB.html ，GEOS WKB https://libgeos.org/specifications/wkb/ ，TopoJSON规范 https://github.com/topojson/topojson-specification 。
