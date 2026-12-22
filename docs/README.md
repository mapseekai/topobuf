# TopoBuf 文档

TopoBuf 0.3.0-alpha.1 提供原始 Float64 坐标存储、共享拓扑、列式属性、独立 Chunk、Rust 转换链路以及浏览器 TS/WASM 消费接口。

| 文档 | 内容 |
|---|---|
| [构建预览包](PREVIEW.zh-CN.md) | 本地构建、安装与校验，含[英文版](PREVIEW.md) |
| [空间读写对照](SPATIAL-BENCHMARK.md) | 体积、写入与视口读取 |
| [能力说明](IMPLEMENTATION_STATUS.md) | 几何、坐标、属性、转换、分块和浏览器能力 |
| [格式规范](FORMAT.md) | wire 0.2 字段、布局、引用及校验规则 |
| [转换与接入](CONVERSIONS.md) | WKB/EWKB、GeoJSON、TopoJSON、PostGIS 和 NDJSON |
| [浏览器接口](BROWSER.md) | TypeScript、WASM、TypedArray、HTTP Range 与 Worker |
| [架构与资源管理](ARCHITECTURE.md) | 执行路径、完整数据上下文、内存所有权与预算 |
| [验证总览](VERIFICATION.md) | 分阶段功能回归、浏览器验证和真实数据指标 |
| [真实数据基准](BENCHMARKS.md) | building / LUCC 格式体积、读取、内存及内部占用 |
| [测试与复现](TESTING.md) | 编译、测试、数据库及基准的运行步骤 |
| [版本变更](../CHANGELOG.md) | 按版本记录交付能力和接入变化 |

构建和首次使用从项目 [README](../README.zh-CN.md) 开始；数据消费方案评估从 [基准总览](BENCHMARKS.md) 开始。
