# 原始验证日志说明

本目录保存各版本执行验证时生成的原始日志和 JSON 汇总。

| 文件前缀 | 对应阶段 |
|---|---|
| `lossless-v02-*` | 0.2.0 原始 Float64 坐标验证 |
| `repairs-v021-*` | 0.2.1 Schema、CRS、空数据、增量输出和预算验证 |
| `browser-v022-*` | 0.2.2 TS/WASM、Worker、HTTP 协议和构建验证 |
| 其余首版文件 | 0.1.0 历史实现验证 |

汇总结果见 [验证总览](../VERIFICATION.md)，真实数据体积和字节分解见 [基准资料](../benchmarks/README.md)。
