# TopoBuf 文档

TopoBuf 0.3.0-alpha.1（wire 0.2）的文档按使用场景分为四类。

## 使用与接入

- [命令行示例](CLI.md)（中英双语，解压预览包后的 `encode`、`inspect`、`decode`、`validate` 用法）
- [转换与接入](CONVERSIONS.md)（WKB/EWKB、NDJSON、GeoJSON、TopoJSON、PostGIS 和 Rust API）
- [浏览器运行时（中文）](BROWSER.md)（TS/WASM 解码、TypedArray 所有权、HTTP Range 与 Worker 部署）
- [Read a viewport in the browser（English）](BROWSER.en.md)（快速构建与按视口请求分块）

## 协议与架构

- [wire 0.2 格式规范](FORMAT.md)（字段布局、坐标位模式、Arc 引用、ShuffleZstd 与校验规则）
- [架构与资源管理](ARCHITECTURE.md)（执行路径、外部排序、16 叉内存索引、预算与默认上限）

## 性能基准

- [基准报告总览](benchmarks/README.md)（汇总 `0.3.0-alpha.1` 空间排序、分块、外部排序及 `0.2.2` building/LUCC 五格式对比）

## 测试与构建

- [测试与复现](TESTING.md)（Rust 回归、PostGIS 集成、浏览器 Playwright 测试与基准脚本入口）
- [构建本地预览包（中文）](PREVIEW.zh-CN.md) 与 [Build a local preview（English）](PREVIEW.md)
- [版本变更](../CHANGELOG.md)

首次使用请看 [README.zh-CN.md](../README.zh-CN.md) 或 [README.md](../README.md)。
