# TopoBuf 0.2.1 修复记录

日期：2026-09-28。该版本修复代码审查中复现的保真和资源控制问题，并完善增量导出。所有坐标仍为原始 Float64 位模式；文件 wire version 保持 0.2。

## 缺陷闭环

| 原问题 | 修复 | 验证 |
|---|---|---|
| TIMESTAMP、Float32、全 NULL 字段重新推断 | Dataset 保存显式 LayerDefinition，重编码沿用原类型 | Rust 二次往返、GeoJSON/TopoJSON 往返 |
| DatasetMetadata.metadata 丢失 | 高层模型、Spool、JSON Context 完整承接 | 原始 origin 等内容保持 |
| GeoJSON NDJSON 丢 WKT | 统一 SpatialReference 与 Context 合并，冲突报错 | 普通/逐行输出 metadata 相同 |
| 空 XYZ、名称、图层顺序丢失 | JSON 扩展和 NDJSON 头保存完整数据集上下文 | 全空和含空图层往返 |
| 高精度属性静默舍入 | 数值属性转换前执行十进制规范化检查，无法安全表示时报错 | 极大数、小数额外有效位、f32溢出 |
| NUMERIC Domain 未处理 | 递归解析基础类型，再明确转十进制字符串 | 真实 PostGIS 两层 Domain |
| 空/全 NULL 表无 Schema | 从列类型和 geometry typmod 建立支持类型的定义 | 空表、全 NULL PointZ |
| 本地 SRID 当 EPSG | source_srid 与 EPSG/authority/WKT 分离，数据库内查询映射 | source=910001、EPSG=4326，EWKB原样恢复 |
| Point 总坐标预算漏检 | 合计 Point/MultiPoint 和 Arc 坐标 | 三点对两点上限报错 |
| 写出块超过同限制解码成本 | 写前验证，typed budget 错误自适应二分拆批 | 16KiB下拆批可逐块读取 |
| CLI 导出先物化整库 | GeoJSON/NDJSON回调增量写出，单要素读取只展开目标块 | 10个块、物化上限1仍能逐块导出 |
| 多部件 WKB 写出重复克隆 | 借用式 encode_ref，子部件直接写出 | 64组独立字节回归保持 |

## 接入变化

高层 `Dataset.srid` 是已明确的 EPSG，`source_srid` 是源数据库标识。单独 EWKB 只有源标识时，不再自动允许作为标准经纬度 GeoJSON 输出；确认坐标系后使用 `--epsg`。这不是重投影。

NDJSON 首行新增 `TopoBufContext` v1。应用需要读取此头，再处理后续要素。没有上下文的旧输入仍支持，但无法保留它从未描述的信息。

已声明 Schema 是约束。修改字段后需要显式更新定义，或移除该图层的定义后重新推断；不能靠一次重编码偷偷改变字段类型。

## 资源与性能边界

单 Chunk 可读取不代表所有 Chunk 可以同时物化。`read_all` 累计限制仍存在；增量 API 保留元数据、索引和当前块。Writer 的预先解码校验增加 CPU 成本，本轮不宣称吞吐或压缩率提升。

输入端 PostGIS/NDJSON 仍使用全局 Schema 和范围的两遍磁盘缓存。TopoJSON 输出仍重建全局拓扑；空间 BBox 是 Chunk 粗筛。没有自动裁切、简化、吸附或任何有损降精度。

本轮没有新增 GeometryCollection、M/ZM、浏览器 TS/WASM、HTTP 客户端、空间 RTree、XOR 压缩模式或 Node/Edge 网络模型。这些是后续能力扩展，不与已复现缺陷的修复混为一谈。

## 实际结果与来源

测试结果、执行环境和日志见 [VERIFICATION.md](VERIFICATION.md)。未提交或推送代码，未发布到 crates.io；许可证和生产规模验证仍需单独确定。

数据库实现依据：PostgreSQL pg_type 的 typbasetype/typtypmod（https://www.postgresql.org/docs/current/catalog-pg-type.html）；PostGIS spatial_ref_sys 的本地标识、authority 与 WKT（https://postgis.net/docs/using_postgis_dbmanagement.html）。
