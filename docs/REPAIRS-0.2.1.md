# TopoBuf 0.2.1 数据保真与增量能力

记录日期：2026-09-28。该版本保持 FLOAT64_BITS 坐标契约和 wire 0.2，完善数据上下文与资源控制。

## 能力与验证

| 能力 | 实现方式 | 验证内容 |
|---|---|---|
| 显式字段类型保留 | Dataset 保存 LayerDefinition，重编码沿用原类型 | TIMESTAMP、Float32、全 NULL 列二次往返 |
| 自定义元数据 | Dataset、Spool、JSON Context 共用 Metadata | origin 等内容原样保留 |
| 完整坐标参考 | SpatialReference 与 Context 合并，冲突检查 | 普通 JSON 与 NDJSON 的 WKT、Metadata 一致 |
| 空数据上下文 | 扩展成员与 Context 头保存名称、维度和图层 | 空 XYZ、空图层及图层顺序 |
| 数值精度保护 | 转换前执行十进制规范化检查 | 大数、额外有效位、Float32 范围 |
| Numeric Domain 解析 | 递归识别基础类型，转换为十进制字符串 | PostGIS 两层 Domain |
| 空表 Schema | 从列类型与 geometry typmod 建立定义 | 零行和全 NULL PointZ |
| CRS 来源区分 | source_srid、EPSG、authority、WKT 分别保存 | source=910001、EPSG=4326、EWKB 原样恢复 |
| 合计坐标预算 | Point/MultiPoint 与 Arc 统一统计 | 三点输入与两点上限的受控处理 |
| 自适应拆批 | 写前校验，BudgetExceeded 触发二分 | 16 KiB 预算下逐块读取 |
| 增量导出 | GeoJSON/NDJSON 回调及单要素块定位 | 十个块在有限物化预算下导出 |
| 借用式 WKB 写出 | encode_ref 直接写子部件 | 64 组独立字节回归 |

## 接入约定

高层 `Dataset.srid` 表示明确的 EPSG，`source_srid` 表示源数据库标识。独立 EWKB 导出标准经纬度 GeoJSON 时，调用方通过 `--epsg` 确认权威坐标参考；坐标值保持输入原样。

NDJSON 首行 `TopoBufContext` v1 保存完整数据集定义，随后处理逐行要素。无头输入保留基于记录的全局推断路径。已声明 Schema 随数据集保留，修改字段时同步更新定义，或显式选择重新推断。

## 执行方式

增量 API 驻留 Metadata、索引和当前块，`read_all` 使用单独的总物化预算。Writer 写前验证结构与展开成本；PostGIS/NDJSON 输入使用两遍磁盘缓存；TopoJSON 在完整选择集上构建全局拓扑。每个 Feature 保持完整几何及原始精度。

## 验证依据

该阶段完成 102 项 Rust 回归、5 项独立数据库集成、40 项 CLI smoke、28 次修复场景命令验证，以及 64 组独立 WKB/EWKB 字节往返。分阶段数量和日志见 [验证总览](VERIFICATION.md)。

数据库实现参考 PostgreSQL pg_type 的 typbasetype/typtypmod（https://www.postgresql.org/docs/current/catalog-pg-type.html）与 PostGIS spatial_ref_sys（https://postgis.net/docs/using_postgis_dbmanagement.html）。
