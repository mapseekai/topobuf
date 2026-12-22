# 转换与接入

在 TopoBuf 0.3.0-alpha.1 中，所有输入适配器都解析到同一套 `Dataset`、`Layer`、`Feature`、`Geometry`、`SpatialReference` 和字段 Schema，输出统一使用原始 `f64` 位模式与块内共享 Arc 编码。

## 1. WKB 与 EWKB

专用 Rust 解析器支持六类几何的 XY、ISO XYZ、EWKB XYZ/SRID 及大小端字节序，逐个校验子几何字节序、类型、维度、父级 SRID 与长度完整性。

- `--srid` 或 `srid_hint` 写入 `Dataset.source_srid`（源数据库标识）。
- `Dataset.srid` 只保存已确认的 EPSG，需要通过 `--epsg` 或 `Dataset::set_reference` 显式设置。
- 赋值 CRS 标识不会修改坐标值，投影变换应在输入前完成。
- `POINT EMPTY`（全 NaN 哨兵）、整体 `MultiPoint EMPTY`、空线、空面以及多部件中的 EMPTY 子项都会保留空几何语义。普通坐标必须是有限 `f64`。

```sh
topobuf encode input.ewkb out/data.topobuf
topobuf encode input.ewkb out/known-crs.topobuf --epsg 4326
topobuf decode out/data.topobuf out/first.ewkb --to ewkb --feature-index 0
topobuf decode out/data.topobuf out/first.wkb --to wkb --feature-index 0 --big-endian
```

导出单个 WKB/EWKB 时用 `--feature-index` 指定要素，多图层文件附加 `--layer`。批量记录或含 NULL 几何的数据请使用 NDJSON。

## 2. 批量 WKB/EWKB NDJSON

导出首行是 `TopoBufContext` v1 上下文头（保存完整 Schema、空图层、CRS、名称与 Metadata，`features` 数组为空），后续每行是一个要素。输入同时兼容有头和无头格式，有头输入按首行定义还原数据集，无头输入执行全局类型推断。

```json
{"type":"TopoBufContext","version":1,"dataset":{"name":"pipes","dimensions":3,"srid":null,"source_srid":910001,"wkt":"LOCAL_CS[\"grid\"]","authority":null,"metadata":{},"schemas":{},"layers":[{"name":"pipes","geometry_type":3,"features":[]}]}}
{"layer":"pipes","geometry_type":3,"srid":4326,"id":17,"wkb":"01020000000200000000000000000000000000000000000000000000000000f03f000000000000f03f","properties":{"material":"PE","diameter":110}}
```

- `geometry_type` 取值为 `1` Point、`2` MultiPoint、`3` LineString、`4` MultiLineString、`5` Polygon、`6` MultiPolygon。NULL 几何记录必须通过该字段或 `--geometry-type` 注明类型。
- 属性键缺失、显式 NULL 与实际值各自独立保留。ID 支持精确 64 位整数或字符串，JavaScript 读取大整数请使用 `BigInt`。
- `.ndjson` 扩展名默认按 WKB NDJSON 读取，逐行 GeoJSON 请显式指定 `--from geojson-ndjson`。
- 输入端通过 `Spool` 写入单个临时文件并完成外部排序，输出端通过 `Reader::for_each_feature` 逐 Chunk 流式写出。

## 3. GeoJSON

支持 `Geometry`、`Feature` 和 `FeatureCollection` 输入。混合几何类型会自动拆分为同质 `Layer`。标准 GeoJSON 的经纬度默认按 EPSG:4326 解释。

- 默认输出要求源数据为 EPSG:4326。导出原生 CRS 的 GeoJSON 形状数据时加 `--allow-native-json`（Rust 调用传 `geojson::CrsOutput::Native`），CRS 定义写入扩展字段。
- GeoJSON 与 TopoJSON 共用 `topobuf:dimensions`、`topobuf:name`、`topobuf:layers`、`topobuf:schemas`、`topobuf:metadata` 和 `topobuf:reference` 六个扩展成员。
- 单要素的图层名与 NULL 几何类型分别用 `topobuf:layer` 与 `topobuf:geometryType` 表达。空 `Point` 输出 `coordinates: []`，Polygon 保留原始环起点、角色与方向。

## 4. TopoJSON

支持命名 `objects`、原始坐标 Arc、带 `transform` 的 Arc 以及正负 Arc 引用（负引用按 `-index - 1` 还原）。XY 按 `transform` 与 Delta 解码，附加的 Z 作为绝对值保留。

导出会在完整选择集上构建全局 Topology，输出绝对 `f64` 坐标、新 Arc 编号和字典。因为全局拓扑受整文件全量构建预算限制，超大规模数据分段读取建议使用 TopoBuf Chunk 格式。

## 5. PostGIS

表与视图模式直接读取数据库目录、`typmod` 与 `spatial_ref_sys`。SQL 模式接受自定义 `SELECT`，结果列约定如下。

| 字段 | PostgreSQL 类型 | 含义 |
| --- | --- | --- |
| `wkb` | `bytea` | `ST_AsEWKB(geom)`，允许为 NULL |
| `id` | `json` 或 `jsonb`（可选） | 要素 ID |
| `properties` | `json` 或 `jsonb`（可选） | 标量属性对象 |

```sql
SELECT ST_AsEWKB(geom) AS wkb,
       to_jsonb(gid) AS id,
       jsonb_build_object('name', name, 'amount', amount::text) AS properties
FROM public.parcels
ORDER BY gid;
```

- 表模式会递归解析嵌套 `NUMERIC` Domain，`NUMERIC` 与 `MONEY` 转为十进制字符串。整数、布尔、Float32/64、文本、UUID、日期时间和枚举均生成对应 Schema。
- 事务固定为只读 `REPEATABLE READ`，通过 `prepare/bind/query_portal` 游标分批写入 `Spool`，快照提交后再做拓扑构建与压缩。默认 `batch-size` 为 `1,000`，`statement timeout` 为 `300,000 ms`。
- 默认使用 TLS `Require` 模式校验证书与主机名，连接串通过环境变量传入。仅本机或隔离测试库才显式加 `--allow-plaintext`。
- `spatial_ref_sys` 解析出的 `authority`/`code` 或 WKT 与 `source_srid` 分开保存，还原 EWKB 时优先写回 `source_srid`。

## 6. Rust API 要点

`topobuf` 与 `topobuf-postgis` 均使用各自导出的 `Error` 与 `Result<T>`，并通过 `is_*()` 查询错误类别。

- **强类型模型**。`Dataset.dimensions` 使用 `Dimensions`（`Xy` / `Xyz`），`Layer.geometry_type` 使用 `GeometryKind`，`LayerDefinition.id_type` 使用 `IdKind`。JSON 序列化仍保持原整数，反序列化时自动校验合法性。
- **CRS 构造**。使用 `SpatialReference::new(epsg, wkt, source_srid, authority)` 构造并通过 `epsg()`、`wkt()`、`source_srid()`、`authority()`、`ewkb_srid()` 读取。
- **WKB 与 GeoJSON**。`wkb::decode` 返回 `WkbGeometry`，`wkb::encode_ref` 支持借用几何直接写出，`geojson::to_value` 接收 `CrsOutput::Rfc7946` 或 `CrsOutput::Native`。
- **流式写入**。通过 `Spool::new(storage, SpoolOptions { ... })` 创建临时存储，逐行调用 `push_wkb` 或 `push_feature`，最后调用 `write_to`。若写入失败应丢弃当前 `Spool` 实例。
- **PostGIS 导出**。使用 `ExportOptions::table(...)` 或 `ExportOptions::query(...)` 配合链式 setter 配置选项，传入 `export` 或 `export_from_client`。
- **自动拆批**。`Writer::write_batch` 遇到 `error.is_budget_exceeded()` 时会自动二分拆批，保留完整要素、顺序与精度。

## 相关规范与实测

实测体积与转换耗时见 [building 报告](benchmarks/BUILDING-2026-09-28.md)、[LUCC 报告](benchmarks/LUCC-2026-09-28.md) 与 [基准报告总览](benchmarks/README.md)，复现步骤见 [测试与复现](TESTING.md)。

外部规范见 [PostGIS ST_AsEWKB](https://postgis.net/docs/ST_AsEWKB.html)、[GEOS WKB](https://libgeos.org/specifications/wkb/) 和 [TopoJSON 规范](https://github.com/topojson/topojson-specification)。
