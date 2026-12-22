# TopoBuf 文档

TopoBuf `0.3.0-alpha.1`（wire `0.2`）文档按读者任务分为四类。首次接触项目请先看 [README.zh-CN.md](../README.zh-CN.md) 或 [README.md](../README.md)。

## 开始使用

| 文档 | 内容 |
| --- | --- |
| [命令行示例](CLI.md) | 预览包解压后的 `encode`、`inspect`、`decode`、`validate` 常用命令（中英分节） |
| [转换与接入](CONVERSIONS.md) | WKB/EWKB、NDJSON、GeoJSON、TopoJSON、PostGIS 接入规则与 Rust API 用法 |
| [浏览器运行时（中文）](BROWSER.md) | TS/WASM 架构、TypedArray 所有权、HTTP Range 部署与 Worker 池配置 |
| [Read a viewport in the browser（English）](BROWSER.en.md) | 浏览器快速构建与按视口请求分块 |

## 协议与架构

| 文档 | 内容 |
| --- | --- |
| [wire 0.2 格式规范](FORMAT.md) | 二进制头尾、帧结构、坐标位模式、Arc 引用、ShuffleZstd 与校验规则 |
| [架构与资源管理](ARCHITECTURE.md) | crate 职责、编码路径、外部排序、16 叉索引、内存边界与默认预算 |

## 性能基准

| 文档 | 内容 |
| --- | --- |
| [基准报告总览](benchmarks/README.md) | `0.3.0-alpha.1` 空间排序、分块、外部排序及 `0.2.2` building/LUCC 五格式对比 |

## 测试与发布

| 文档 | 内容 |
| --- | --- |
| [测试与复现](TESTING.md) | 静态检查、Rust 单测与集成测试、PostGIS 实库、Playwright 与基准脚本入口 |
| [构建本地预览包（中文）](PREVIEW.zh-CN.md) / [English](PREVIEW.md) | 本地打包、SHA256 校验与离线安装说明 |
| [更新日志](../CHANGELOG.md) | 按 Keep a Changelog 分层的版本变更记录 |
