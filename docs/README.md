# TopoBuf 文档

这里汇总 TopoBuf 0.3.0-alpha.1 的规范、接入指南、验证记录与基准报告。

| 文档 | 内容 |
|---|---|
| [构建预览包](PREVIEW.zh-CN.md) | 本地构建、安装与校验（另有 [英文版](PREVIEW.md)） |
| [命令行示例](CLI.md) | 预览包 CLI 解压、校验与分块参数用法（中英双语） |
| [空间读写对照](SPATIAL-BENCHMARK.md) | 空间排序、分层索引和无损压缩对体积、写入及视口读取的影响 |
| [多图层分块对照](PARTITION-BENCHMARK.md) | `spatial`、`layer`、`sequential` 三种分块模式的共享率、体积与耗时 |
| [能力说明](IMPLEMENTATION_STATUS.md) | 几何、坐标、属性、转换、分块和浏览器能力清单 |
| [格式规范](FORMAT.md) | wire 0.2 字段、字节布局、引用和校验规则 |
| [转换与接入](CONVERSIONS.md) | WKB/EWKB、GeoJSON、TopoJSON、PostGIS 和 NDJSON |
| [浏览器接口](BROWSER.md) | TypeScript、WASM、TypedArray、HTTP Range 和 Worker |
| [架构与资源管理](ARCHITECTURE.md) | 执行路径、数据上下文、内存所有权与预算 |
| [验证总览](VERIFICATION.md) | 功能回归、浏览器测试与真实数据指标 |
| [真实数据基准](BENCHMARKS.md) | building 和 LUCC 的体积、读取、内存与字节分解 |
| [测试与复现](TESTING.md) | 编译、测试、数据库与基准的运行步骤 |
| [版本变更](../CHANGELOG.md) | 各版本的改动与接入变化 |

首次构建与试用看中文 [README](../README.zh-CN.md)，选型对比看 [基准总览](BENCHMARKS.md)。
