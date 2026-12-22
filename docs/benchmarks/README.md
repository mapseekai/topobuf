# 数据集基准报告

[对比总览](../BENCHMARKS.md) 汇总两份数据的文件大小、读取速度、共享拓扑和 LUCC 内部占用。

| 数据集 | 详细报告 | 机器可读数据 | 复现说明 |
|---|---|---|---|
| building · XYZ 建筑 | [报告](BUILDING-2026-09-28.md) | [JSON](data/BUILDING-2026-09-28.json) | [步骤](../../benchmarks/building/README.md) |
| LUCC · XY 地类 | [报告](LUCC-2026-09-28.md) | [JSON](data/LUCC-2026-09-28.json) | [步骤](../../benchmarks/lucc/README.md) |
| Natural Earth · 千万行外部排序 | [报告](EXTERNAL.md) | [JSON](data/EXTERNAL.json) | [步骤](../../scripts/benchmark_streams/README.md) |
| Natural Earth · 多图层流式写入 | [报告](STREAMS.md) | [JSON](data/STREAMS.json) | [步骤](../../scripts/benchmark_streams/README.md) |

每份报告明确记录数据特征、依赖版本、压缩方式、计时终点和保真验证规则，指标按对应测试条件解释。
