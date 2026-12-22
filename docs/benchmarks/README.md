# 基准报告总览

这里汇总 TopoBuf 的全部性能基准与空间占用报告。按版本和主题索引如下。

## 报告索引

| 版本 | 主题 | 报告 | 数据文件 | 复现步骤 |
| --- | --- | --- | --- | --- |
| `0.3.0-alpha.1` | 空间排序、分层索引与自适应压缩 | [SPATIAL.md](SPATIAL.md) | 见报告内表格 | [scripts/benchmark_spatial.py](../../scripts/benchmark_spatial.py) |
| `0.3.0-alpha.1` | 多图层分块模式对照 | [PARTITION.md](PARTITION.md) | [partition.jsonl](partition.jsonl) | [scripts/benchmark_partition.py](../../scripts/benchmark_partition.py) |
| `0.3.0-alpha.1` | 千万行外部排序（PostGIS 与 NDJSON） | [EXTERNAL.md](EXTERNAL.md) | [EXTERNAL.json](data/EXTERNAL.json) | [复现说明](../../scripts/benchmark_streams/README.md) |
| `0.3.0-alpha.1` | Natural Earth 多图层流式写入基线 | [STREAMS.md](STREAMS.md) | [STREAMS.json](data/STREAMS.json) | [复现说明](../../scripts/benchmark_streams/README.md) |
| `0.2.2` | building（XYZ 建筑）五格式对比 | [BUILDING-2026-09-28.md](BUILDING-2026-09-28.md) | [BUILDING JSON](data/BUILDING-2026-09-28.json) | [复现说明](../../benchmarks/building/README.md) |
| `0.2.2` | LUCC（XY 地类）五格式与字节分解 | [LUCC-2026-09-28.md](LUCC-2026-09-28.md) | [LUCC JSON](data/LUCC-2026-09-28.json) | [复现说明](../../benchmarks/lucc/README.md) |

## 0.2.2 横向对比摘要（building 与 LUCC）

以下汇总 2026-09-28 在 TopoBuf `0.2.2`（wire `0.2`）上对 building 和 LUCC 的实测数据。

### 数据与环境

| 数据集 | 源文件 MiB | 要素数 | 坐标位置数 | 几何 | 属性字段 |
| --- | ---: | ---: | ---: | --- | ---: |
| building | 106.67 | 251,014 | 1,534,849 | XYZ MultiPolygon | 2 |
| LUCC | 126.98 | 9,384 | 4,345,620 | XY MultiPolygon | 25 |

测试环境为 Apple M4、16 GiB、macOS 15.6.1、Node 22.23.1、Chromium 145.0.7632.6 和 GDAL 3.12.2。对比库为 `topojson-server` 3.0.1、`topojson-client` 3.1.0、`flatgeobuf` 4.5.0、`apache-arrow` 21.2.0 和 TopoBuf `0.2.2`。building 包含 251,014 个面和 251,014 个环。LUCC 包含 9,384 个面和 91,024 个环，其中 `osm_id`、`type`、`other_tags` 有非空值，其余 22 个字段全为 NULL。

### 体积与浏览器完整还原耗时

| 格式 | building MiB | building ms | LUCC MiB | LUCC ms |
| --- | ---: | ---: | ---: | ---: |
| GeoJSON（紧凑版） | 88.50 | 220.10 | 109.63 | 344.30 |
| TopoJSON（严格保序） | 84.80 | 240.60 | 101.72 | 358.20 |
| FlatGeobuf（有空间索引） | 77.90 | 151.30 | 70.75 | 87.10 |
| FlatGeobuf（无空间索引） | 67.69 | 150.60 | 70.37 | 85.30 |
| GeoArrow IPC（原生几何列） | 39.94 | 62.30 | 70.10 | 70.50 |
| GeoArrow IPC（内部 Zstd） | 18.88 | 未测 | 57.93 | 未测 |
| TopoBuf（原始坐标编码） | 38.78 | 140.30 | 64.08 | 147.00 |
| TopoBuf（Zstd） | 17.62 | 248.50 | 52.92 | 430.80 |
| TopoBuf（Gzip） | 17.60 | 225.30 | 47.88 | 400.60 |
| TopoBuf（Brotli） | 15.61 | 230.30 | 40.35 | 450.10 |

### 整文件 gzip-6 对比

| 格式 | building MiB | LUCC MiB |
| --- | ---: | ---: |
| GeoJSON（紧凑版） | 20.79 | 33.65 |
| TopoJSON（严格保序） | 20.84 | 30.58 |
| FlatGeobuf（有空间索引） | 24.30 | 50.10 |
| FlatGeobuf（无空间索引） | 17.12 | 50.69 |
| GeoArrow IPC（原生几何列） | 16.34 | 49.92 |
| TopoBuf（原始坐标编码） | 17.46 | 47.91 |

### 共享 Arc 与 LUCC 内部占用

| 指标 | building | LUCC |
| --- | ---: | ---: |
| Chunk | 26 | 19 |
| Arc | 252,775 | 168,514 |
| Arc 引用 | 252,775 | 194,689 |
| 重复使用的 Arc | 0 | 26,175 |
| 输入坐标位置 | 1,534,849 | 4,345,620 |
| 实际保存坐标位置 | 1,536,610 | 4,100,940 |
| 坐标数量变化 | 增加 1,761 | 减少 244,680（5.63%） |

| LUCC 原始未压缩部分 | 字节 | 占比 |
| --- | ---: | ---: |
| Float64 坐标 | 65,615,040 | 97.646% |
| Arc offsets | 501,245 | 0.746% |
| 几何层级 offsets | 216,083 | 0.322% |
| Arc 方向引用 | 409,479 | 0.609% |
| 属性值与字典索引 | 260,703 | 0.388% |
| 属性存在性与 NULL 位图 | 25,982 | 0.039% |
| 字符串字典 UTF-8 | 136,875 | 0.204% |
| 其余协议、元数据、分块头与索引 | 31,687 | 0.047% |
| 合计 | 67,197,094 | 100% |

### 结论要点

- 浏览器内存完整还原速度上，GeoArrow 在两份数据中都最快（62.3 ms 与 70.5 ms）。
- 未压缩体积上，TopoBuf 最小（38.78 MiB 与 64.08 MiB）。整文件 gzip-6 后，building 上 GeoArrow 最小（16.34 MiB），LUCC 上严格保序 TopoJSON 最小（30.58 MiB）。
- LUCC 中坐标占 97.65%，属性、位图和字典合计 0.4039 MiB（不到 1%）。后续优化体积或读取速度应聚焦可逆坐标编码与解压路径。
- 官方 `topojson-server` 3.0.1 处理 building 时出现 18,302 个要素差异（8,648 个环移位或反向，9,654 个 Z 值变化），LUCC 出现 2,411 个要素环重排，因此主表使用本项目导出的严格保序版本。
- building 的 TopoBuf CLI 导出峰值内存约 1.35 至 1.41 GiB，LUCC 基准入口约 1,183 至 1,236 MiB。详细方法与逐格式数据见上方各专题报告。
