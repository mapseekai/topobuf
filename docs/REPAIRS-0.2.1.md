# TopoBuf 0.2.1 数据保真与增量能力

记录日期为 2026-09-28。0.2.1 维持 `FLOAT64_BITS` 位级无损要求与 wire 0.2，补齐数据上下文保留、精度校验和增量导出。

## 改动与验证

| 能力 | 实现方式 | 验证内容 |
|---|---|---|
| 显式字段类型保留 | `Dataset` 保存 `LayerDefinition`，重编码沿用原类型 | TIMESTAMP、Float32 与全 NULL 列二次往返 |
| 自定义元数据 | `Dataset`、`Spool` 和 JSON Context 共用 Metadata | `origin` 等字段原样保留 |
| 完整坐标参考 | `SpatialReference` 与 Context 合并并检查冲突 | 普通 JSON 与 NDJSON 的 WKT、Metadata 一致 |
| 空数据上下文 | 扩展成员与 Context 头保存名称、维度和图层 | 空 XYZ、空图层与图层顺序 |
| 数值精度保护 | 转换前做十进制规范化校验 | 大数、额外有效位与 Float32 溢出 |
| Numeric Domain 解析 | 递归查找基础类型，转成十进制字符串 | PostGIS 两层 Domain |
| 空表 Schema | 从列类型和 geometry typmod 生成定义 | 零行表和全 NULL PointZ 表 |
| CRS 来源区分 | 分开保存 `source_srid`、EPSG、authority 和 WKT | `source=910001`、`EPSG=4326`、EWKB 原样恢复 |
| 合计坐标预算 | Point、MultiPoint 与 Arc 统一计数 | 三点输入配两点上限的受控拦截 |
| 自适应拆批 | 写前校验，遇 `BudgetExceeded` 触发二分 | 16 KiB 预算下逐块读取 |
| 增量导出 | GeoJSON/NDJSON 回调与单要素块定位 | 10 个块在有限内存预算下导出 |
| 借用式 WKB 写出 | `encode_ref` 直接写子部件 | 64 组独立字节回归 |

## 接入约定

高层 `Dataset.srid` 只保存已确认的 EPSG，`source_srid` 保存源数据库标识。把独立 EWKB 导出为标准经纬度 GeoJSON 时，需要通过 `--epsg` 明确指定权威参考，坐标值保持不变。

NDJSON 导出首行是 `TopoBufContext` v1，用来传递完整数据集定义。输入端仍兼容无头记录，并对其做全局类型推断。显式 Schema 会随数据集一路保留，改字段时请同步更新或删掉旧定义再重新推断。

## 执行方式

增量 API 只在内存常驻 Metadata、索引和当前 Chunk，`read_all` 则单独累计全量读取预算。`Writer` 写出前先检查结构和展开成本，PostGIS 与 NDJSON 走两遍磁盘 `Spool`，TopoJSON 在完整选择集上重建全局拓扑。单个 Feature 始终保持完整几何和原始精度。

## 验证结果

0.2.1 通过 102 项 Rust 回归、5 项隔离 PostGIS 测试、40 项 CLI smoke、28 次修复场景命令验证和 64 组 Python 独立 WKB/EWKB 字节往返。原始日志见 [验证总览](VERIFICATION.md)。

数据库实现参考 PostgreSQL `pg_type` 的 `typbasetype`/`typtypmod`（https://www.postgresql.org/docs/current/catalog-pg-type.html）和 PostGIS `spatial_ref_sys`（https://postgis.net/docs/using_postgis_dbmanagement.html）。
