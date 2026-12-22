# 数据集基准报告

两份数据的横向对比见 [基准总览](../BENCHMARKS.md)。

| 数据集 | 详细报告 | 机器可读数据 | 复现步骤 |
|---|---|---|---|
| building（XYZ 建筑） | [报告](BUILDING-2026-09-28.md) | [JSON](data/BUILDING-2026-09-28.json) | [步骤](../../benchmarks/building/README.md) |
| LUCC（XY 地类） | [报告](LUCC-2026-09-28.md) | [JSON](data/LUCC-2026-09-28.json) | [步骤](../../benchmarks/lucc/README.md) |
| Natural Earth（千万行外部排序） | [报告](EXTERNAL.md) | [JSON](data/EXTERNAL.json) | [步骤](../../scripts/benchmark_streams/README.md) |
| Natural Earth（多图层流式写入） | [报告](STREAMS.md) | [JSON](data/STREAMS.json) | [步骤](../../scripts/benchmark_streams/README.md) |

各报告内记录了数据特征、依赖版本、压缩方式、计时起点终点和保真校验规则。
