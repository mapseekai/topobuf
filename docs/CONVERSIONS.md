# 转换与接入

TopoBuf 0.3.0-alpha.1 的输入适配器共用 Geometry、Feature、Dataset、SpatialReference 和字段 Schema，输出采用原始 Float64 位模式及共享 Arc 编码。

## WKB / EWKB

WKB/EWKB 通过专用 Rust 二进制解析器直接进入统一几何模型。支持六类几何的 XY、ISO XYZ、EWKB XYZ/SRID 以及大小端。解析器逐个读取子几何的字节序，检查类型、维度、父级 SRID、长度及完整性。

WKB/EWKB 路线中，`--srid` 或 `srid_hint` 补充或校验源数据库标识，保存到 `Dataset.source_srid`。`Dataset.srid` 表示已明确的 EPSG；调用方使用 `--epsg` 或 `Dataset::set_reference` 设置权威定义。坐标参考标识的赋值保持原始坐标值，需要坐标变换时由调用方在输入阶段显式完成。

支持 POINT EMPTY 的全 NaN 哨兵、整体 MultiPoint EMPTY、空线、空面，以及 MultiLineString/MultiPolygon 中的 EMPTY 子项。普通坐标取有限 Float64，解析过程同时校验几何完整性。

无损验收标准为每个 XY/XYZ 分量的 `to_bits()` 一致，并保持原始部件、环、顶点顺序及重复次数。输出封装按所选字节序和方言生成，EMPTY 按空几何语义恢复。相同封装条件下的规范化 WKB 样例另有逐字节往返校验。

```sh
./target/release/topobuf encode input.ewkb out/data.topobuf
./target/release/topobuf encode input.ewkb out/known-crs.topobuf --epsg 4326
./target/release/topobuf decode out/data.topobuf out/first.ewkb --to ewkb --feature-index 0
./target/release/topobuf decode out/data.topobuf out/first.wkb --to wkb --feature-index 0 --big-endian
```

单个 WKB/EWKB 输出使用 `--feature-index` 选择几何，多个图层可附加 `--layer`。批量记录与 NULL 几何使用 NDJSON 表达，NULL 和 EMPTY 分别保持各自语义。

## 批量 WKB/EWKB NDJSON

导出的首行为 `TopoBufContext` v1 上下文头，后续每行保存一个要素。头中的数据集包含完整 Schema、空图层、CRS、名称及 Metadata，并以空 features 数组描述图层。

```json
{"type":"TopoBufContext","version":1,"dataset":{"name":"pipes","dimensions":3,"srid":null,"source_srid":910001,"wkt":"LOCAL_CS[\"grid\"]","authority":null,"metadata":{},"schemas":{},"layers":[{"name":"pipes","geometry_type":3,"features":[]}]}}
```

输入允许有头和无头两种记录序列。有头输入按首行定义还原数据集；无头输入按记录执行全局类型推断。应用读取首行后区分 Context 与 Feature，Context 在要素之前出现一次。

```json
{"layer":"pipes","geometry_type":3,"srid":4326,"id":17,"wkb":"01020000000200000000000000000000000000000000000000000000000000f03f000000000000f03f","properties":{"material":"PE","diameter":110}}
```

`geometry_type` 使用 1 Point、2 MultiPoint、3 LineString、4 MultiLineString、5 Polygon、6 MultiPolygon。NULL 记录通过该字段或 `--geometry-type` 指定类型。属性键的缺失、显式 NULL 与实际值分别保留；ID 使用精确 64 位整数或字符串，JavaScript 大整数消费使用 BigInt。

显式 layer 名原样保留，层内具有统一几何类型。默认分层使用名称与几何类型组合；一个 Dataset 具有统一坐标维度和源参考系统。`.ndjson` 自动按 WKB NDJSON 路线处理，GeoJSON 逐行输入使用 `--from geojson-ndjson`。

输入通过 Spool 有界扫描、临时磁盘和全局统计建立上下文。普通 GeoJSON 与 GeoJSON NDJSON 共用 WKT、Schema 及 Metadata 传递。输出通过 `Reader::for_each_feature` 逐 Chunk 进行，保持层内行序，图层归属由 layer 字段确定。

## Rust API 与执行方式

`wkb::decode` 返回 `WkbGeometry { geometry, dimensions, srid }`；`wkb::to_topobuf` 提供单几何转换；带属性的内存数据通过 `Feature`、`Layer`、`Dataset` 编码。`wkb::encode_ref` 借用几何写出多部件内容。

大批量输入使用 `Spool::push_wkb` 或 `push_feature` 写入 `Read + Write + Seek` 临时存储，完成统计后调用 `write_to`。目录、全局 Schema、范围、当前批次及索引保存在内存。Spool 出错时结束当前实例，以新的导出事务重新处理。

`Writer::write_batch` 根据编码和展开预算二分拆批，保持完整 Feature、顺序与精度。单要素超过预算时返回明确错误；调用方可依据宿主资源调整预算。

## GeoJSON

支持 Geometry、Feature、FeatureCollection 输入。混合几何类型按类型组织为同质 Layer；标准 GeoJSON 的经纬度输入默认解释为 EPSG:4326。

标准 GeoJSON 输出要求明确的 EPSG:4326。`--allow-native-json` 提供原生 CRS 的 GeoJSON-shaped 交换形式，通过扩展字段保存实际坐标参考定义。

GeoJSON 与 TopoJSON 共用以下扩展：`topobuf:dimensions`、`topobuf:name`、`topobuf:layers`、`topobuf:schemas`、`topobuf:metadata`、`topobuf:reference`。Feature 的图层和 NULL 几何类型由 `topobuf:layer`、`topobuf:geometryType` 表达。全空数据也可保留 XYZ、图层顺序和显式字段类型。

整个 properties 成员缺失或为 NULL 时规范化为 `{}`；单个属性键的缺失和 NULL 独立保存。全 NULL 输入通过显式类型信息确定图层几何类型。EMPTY Point 使用 `coordinates: []` 作为本实现的交换约定，消费方按此约定识别空几何。Polygon 保留原始环起点、角色和方向。

## TopoJSON

支持命名 objects、原始坐标 Arc 与带 Transform 的 Arc，以及正向和负向引用。负引用按 `-index-1` 恢复 Arc ID；XY 根据源 Transform 与 Delta 解出，附加 Z 作为绝对坐标保存。

顶层命名对象的 GeometryCollection 用于表达 Layer 的要素集合；集合成员按六类几何进入对应图层。集合级业务信息可在输入阶段明确映射到数据集或要素上下文。

导出在完整选择集上构建全局 Topology，以绝对 Float64 坐标、重建的 Arc 编号及字典表达结果。坐标无损验收从源 JSON 解析后的 Float64 或原 Transform 解出的 Float64 开始，保持这些值的有序位模式。全局构建使用总物化预算，大规模分段消费可选择 TopoBuf Chunk 输出。

## PostGIS

表和视图模式从数据库目录读取列类型、geometry typmod 和 CRS 定义，安全引用标识符。SQL 模式接受调用方提供的 SELECT，并要求以下结果列：

| 字段 | PostgreSQL 类型 | 含义 |
|---|---|---|
| wkb | bytea | ST_AsEWKB(geom)，可为 NULL |
| id | json/jsonb，可选 | 要素 ID |
| properties | json/jsonb，可选 | 标量属性对象 |

```sql
SELECT ST_AsEWKB(geom) AS wkb,
       to_jsonb(gid) AS id,
       jsonb_build_object('name', name, 'amount', amount::text) AS properties
FROM public.parcels
ORDER BY gid;
```

表模式递归解析 PostgreSQL Domain 的基础类型，包括嵌套 NUMERIC Domain。NUMERIC/MONEY 使用十进制字符串，普通整数、布尔、Float32/64、文本、UUID、日期时间和枚举均具有输出 Schema；UUID 和日期时间等采用字符串交换。应用可通过 SQL 投影把复合业务属性转换为这些标量类型。

数值属性转换带精度检查。可精确往返的类型直接编码，任意精度业务量使用十进制字符串。明确类型的空表或全 NULL PointZ 表从 Schema 及 typmod 恢复维度、图层和字段类型；通用 geometry 或查询结果通过调用方提供的类型、维度与参考系统提示完善定义。

读取使用只读 REPEATABLE READ 事务与 prepare/bind/query_portal 批量游标。数据经 Spool 缓存，数据库快照结束后执行拓扑构建和压缩。默认 batch-size 为 1,000，statement timeout 为 300,000 ms；部署时按快照时长与 VACUUM 需求配置资源。

TLS 使用 Require 模式并验证证书及主机名；环境变量承载连接参数。显式许可的本机或隔离环境可使用 `--allow-plaintext`。SQL 由调用方提供，只读事务与单语句 prepare 提供数据库侧的写入防护，执行账户按最小权限配置。

SRID 经 spatial_ref_sys 映射为 authority/code 或 WKT，并与 source_srid 一同保存。源 SRID=910001、EPSG=4326 可以同时存在；还原 EWKB 优先写回源 SRID。独立来源标识和权威定义分别参与保真校验。

## 数据集验证

[building 报告](benchmarks/BUILDING-2026-09-28.md) 和 [LUCC 报告](benchmarks/LUCC-2026-09-28.md) 提供原始精度转换、属性校验、文件体积与读取结果。[基准总览](BENCHMARKS.md) 按统一测量终点进行解释，复现流程见 [TESTING.md](TESTING.md)。

参考：PostGIS ST_AsEWKB https://postgis.net/docs/ST_AsEWKB.html；GEOS WKB https://libgeos.org/specifications/wkb/；TopoJSON https://github.com/topojson/topojson-specification。
