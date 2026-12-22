# 转换与接入

TopoBuf 0.3.0-alpha.1 的各输入适配器共用同一套 `Geometry`、`Feature`、`Dataset`、`SpatialReference` 和字段 Schema，输出统一采用原始 Float64 位模式与共享 Arc 编码。

## WKB 与 EWKB

专用 Rust 二进制解析器直接把 WKB/EWKB 解析进统一几何模型，支持六类几何的 XY、ISO XYZ、EWKB XYZ/SRID 以及大小端。解析器会逐个读取子几何的字节序，并检查类型、维度、父级 SRID、长度和完整性。

在这条路径上，`--srid` 或 `srid_hint` 用于补充或校验源数据库标识，写入 `Dataset.source_srid`。`Dataset.srid` 只保存已确认的 EPSG，需要通过 `--epsg` 或 `Dataset::set_reference` 显式设置。赋值 CRS 标识不会修改坐标值，投影变换应在输入前完成。

解析器识别 `POINT EMPTY` 的全 NaN 哨兵、整体 MultiPoint EMPTY、空线、空面，以及 MultiLineString 和 MultiPolygon 中的 EMPTY 子项。普通坐标必须是有限 Float64。

无损验收标准是每个 XY/XYZ 分量的 `to_bits()` 一致，且部件、环、顶点顺序和重复次数不变。输出封装按指定字节序和方言生成，EMPTY 按空几何语义恢复。相同封装条件下的规范化 WKB 样例另有逐字节往返校验。

```sh
./target/release/topobuf encode input.ewkb out/data.topobuf
./target/release/topobuf encode input.ewkb out/known-crs.topobuf --epsg 4326
./target/release/topobuf decode out/data.topobuf out/first.ewkb --to ewkb --feature-index 0
./target/release/topobuf decode out/data.topobuf out/first.wkb --to wkb --feature-index 0 --big-endian
```

导出单个 WKB/EWKB 时用 `--feature-index` 指定要素，多图层文件可附加 `--layer`。批量记录和 NULL 几何请使用 NDJSON，以分别保留 NULL 与 EMPTY。

## 批量 WKB 与 EWKB NDJSON

导出时第一行是 `TopoBufContext` v1 上下文头，后面每行是一个要素。上下文头保存完整 Schema、空图层、CRS、名称和 Metadata，图层列表里的 `features` 数组为空。

```json
{"type":"TopoBufContext","version":1,"dataset":{"name":"pipes","dimensions":3,"srid":null,"source_srid":910001,"wkt":"LOCAL_CS[\"grid\"]","authority":null,"metadata":{},"schemas":{},"layers":[{"name":"pipes","geometry_type":3,"features":[]}]}}
```

输入同时兼容有头和无头两种格式。有头输入按首行定义还原数据集，无头输入则基于记录执行全局类型推断。`TopoBufContext` 只允许在要素之前出现一次。

```json
{"layer":"pipes","geometry_type":3,"srid":4326,"id":17,"wkb":"01020000000200000000000000000000000000000000000000000000000000f03f000000000000f03f","properties":{"material":"PE","diameter":110}}
```

`geometry_type` 取值为 1 Point、2 MultiPoint、3 LineString、4 MultiLineString、5 Polygon、6 MultiPolygon。NULL 几何记录通过该字段或 `--geometry-type` 注明类型。属性键的缺失、显式 NULL 和实际值各自保留。ID 支持精确 64 位整数或字符串，JavaScript 读取大整数时请使用 `BigInt`。

显式传入的 `layer` 名称会原样保留，层内几何类型必须统一。未指定时按名称加几何类型组合分层。整个 Dataset 共用统一的坐标维度和源参考系统。`.ndjson` 扩展名默认走 WKB NDJSON 路径，逐行 GeoJSON 需要显式指定 `--from geojson-ndjson`。

输入端通过 `Spool` 有界扫描、写临时磁盘和统计全局上下文。普通 GeoJSON 与 GeoJSON NDJSON 共用相同的 WKT、Schema 和 Metadata 传递方式。输出端通过 `Reader::for_each_feature` 逐 Chunk 写出，维持层内行序，并用 `layer` 字段标识归属。

## Rust API 与执行方式

`wkb::decode` 返回 `WkbGeometry { geometry, dimensions, srid }`，`wkb::to_topobuf` 转换单个几何。带属性的内存数据通过 `Feature`、`Layer`、`Dataset` 编码。`wkb::encode_ref` 可以直接借用几何写出多部件内容。

大批量数据用 `Spool::push_wkb` 或 `push_feature` 写入 `Read + Write + Seek` 的临时存储，统计完成后调用 `write_to`。内存中只常驻目录、全局 Schema、范围、当前批次和索引。若 `Spool` 出错，应丢弃当前实例并重新发起导出。

`Writer::write_batch` 在超过编码或展开预算时会二分拆批，保留完整 Feature、顺序和精度。单要素超限时直接返回错误，调用方可根据宿主资源调整预算。

## GeoJSON

支持 Geometry、Feature 和 FeatureCollection 输入。混合几何类型会自动拆成同质 Layer。标准 GeoJSON 的经纬度默认按 EPSG:4326 解释。

标准 GeoJSON 输出要求源数据明确是 EPSG:4326。若需导出原生 CRS 的 JSON，可加 `--allow-native-json`，此时实际坐标参考定义写入扩展字段。

GeoJSON 和 TopoJSON 共用 `topobuf:dimensions`、`topobuf:name`、`topobuf:layers`、`topobuf:schemas`、`topobuf:metadata` 和 `topobuf:reference` 六个扩展成员。单个 Feature 的图层名和 NULL 几何类型分别用 `topobuf:layer` 与 `topobuf:geometryType` 表达。全空数据集也能借此保留 XYZ 维度、图层顺序和显式字段类型。

整个 `properties` 成员缺失或为 NULL 时会规范化为 `{}`，但单个属性键的缺失和显式 NULL 会分开保留。全 NULL 输入需要显式类型信息来确定几何类型。EMPTY Point 按本实现约定输出 `coordinates: []`。Polygon 保留原始环起点、环角色和方向。

## TopoJSON

支持命名 objects、原始坐标 Arc、带 Transform 的 Arc，以及正负 Arc 引用。负引用按 `-index - 1` 恢复 Arc ID。XY 坐标按源 Transform 和 Delta 解码，附加的 Z 坐标作为绝对值保留。

顶层命名对象的 GeometryCollection 对应 Layer 的要素集合，集合成员按六类几何归入各自图层。集合级的业务字段可以在输入前映射到数据集或要素上下文。

导出会在完整选择集上构建全局 Topology，输出绝对 Float64 坐标、新 Arc 编号和字典。无损验收从源 JSON 解析出的 Float64 或原 Transform 解出的 Float64 起算，核对有序位模式。全局拓扑受整文件全量构建预算限制，超大规模分段读取建议使用 TopoBuf Chunk 格式。

## PostGIS

表和视图模式直接查询数据库目录，读取列类型、geometry typmod 和 CRS 定义，并安全引用标识符。SQL 模式接受自定义 SELECT，结果列要求如下：

| 字段 | PostgreSQL 类型 | 含义 |
|---|---|---|
| `wkb` | `bytea` | `ST_AsEWKB(geom)`，允许为 NULL |
| `id` | `json` / `jsonb`（可选） | 要素 ID |
| `properties` | `json` / `jsonb`（可选） | 标量属性对象 |

```sql
SELECT ST_AsEWKB(geom) AS wkb,
       to_jsonb(gid) AS id,
       jsonb_build_object('name', name, 'amount', amount::text) AS properties
FROM public.parcels
ORDER BY gid;
```

表模式会递归解析 PostgreSQL Domain 的基础类型，支持嵌套 `NUMERIC` Domain。`NUMERIC` 和 `MONEY` 转成十进制字符串，整数、布尔、Float32/64、文本、UUID、日期时间和枚举都会生成对应 Schema（UUID、日期时间等按字符串交换）。复合业务属性可以在 SQL 投影中转为这些标量类型。

数值属性转换会检查精度。可无损往返的类型直接编码，任意精度值请用十进制字符串。明确类型的空表和全 NULL PointZ 表仍能从 Schema 与 typmod 还原维度、图层和字段类型。通用的 `geometry` 列或自定义查询，需要调用方补充类型、维度和参考系统参数。

读取走只读 `REPEATABLE READ` 事务和 `prepare/bind/query_portal` 批量游标。数据先落到 `Spool`，数据库快照结束后再做拓扑构建和压缩。默认 `batch-size` 为 1,000，`statement timeout` 为 300,000 ms，部署时需结合快照时长与 VACUUM 需求调整。

默认 TLS 使用 Require 模式并校验证书与主机名，连接串通过环境变量传入。本机或隔离环境明确需要明文连接时才使用 `--allow-plaintext`。SQL 由调用方提供，数据库侧靠只读事务、单语句 prepare 和最小权限账号防护。

SRID 通过 `spatial_ref_sys` 映射为 `authority`/`code` 或 WKT，并与 `source_srid` 一并保存。例如 `source_srid=910001` 与 `EPSG=4326` 可以共存。还原 EWKB 时优先写回源 SRID，两者在保真校验时分别核对。

## 数据集验证

[building 报告](benchmarks/BUILDING-2026-09-28.md) 和 [LUCC 报告](benchmarks/LUCC-2026-09-28.md) 记录了原始精度转换、属性校验、文件体积与读取速度。汇总对比见 [基准总览](BENCHMARKS.md)，复现步骤见 [TESTING.md](TESTING.md)。

相关规范见 [PostGIS ST_AsEWKB](https://postgis.net/docs/ST_AsEWKB.html)、[GEOS WKB](https://libgeos.org/specifications/wkb/) 和 [TopoJSON 规范](https://github.com/topojson/topojson-specification)。
