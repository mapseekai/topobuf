# 验证总览

下文保留 0.2.2 及更早版本的验证记录。0.3.0-alpha.1 的测试与打包步骤见[本地预览包](PREVIEW.zh-CN.md)。验证资料按功能回归、浏览器执行批次、真实数据基准组织；各项计数与结果归属其链接的原始执行记录。

## 1. 验证体系

| 验证层 | 覆盖内容 | 资料 |
|---|---|---|
| 坐标与数据保真 | Float64 位模式、六类几何、Schema、属性、CRS、NULL/EMPTY | [测试与复现](TESTING.md) |
| 数据库与增量执行 | Domain、空表、源 SRID、游标、Spool、预算及增量输出 | [0.2.1 能力记录](REPAIRS-0.2.1.md) |
| 浏览器运行时 | TS/WASM、三引擎、四种压缩、Range、Worker、Buffer 生命周期 | [浏览器验证](BROWSER-VERIFICATION.md) |
| 独立协议验证 | 原生 HTTP 服务、真实构建产物、版本检查和异常输入 | [协议验证](BROWSER-CONTRACT-VERIFICATION.md) |
| 真实数据指标 | building / LUCC 体积、读取、导出、内存与内部占用 | [基准总览](BENCHMARKS.md) |

## 2. 功能与浏览器执行记录

| 执行记录 | 结果 | 来源 |
|---|---|---|
| 0.2.2 Rust workspace | 108 项通过 | [Rust 日志](verification/browser-v022-rust.log) |
| 0.2.2 浏览器能力回归批次 | Chromium / Firefox / WebKit 各 31 项，共 93 项通过 | [该批次汇总](verification/browser-v022-summary.json) |
| 0.2.2 浏览器交付主套件批次 | 87 项通过，包含开发与生产演示 | [交付记录](verification/browser-v022-completion.json) |
| 0.2.2 独立 HTTP 协议套件 | 39 项通过 | [协议日志](verification/browser-v022-contract.log) |
| CLI smoke / 修复场景 | 40 / 28 次调用验证通过 | [CLI 日志](verification/browser-v022-cli.log) |
| Python 独立 WKB/EWKB | 64 组逐字节往返通过 | [交付记录](verification/browser-v022-completion.json) |
| Native / WASM / TypeScript / Vite | 格式、静态检查及构建通过 | [构建日志](verification/browser-v022-build.log) |

93 项与 87 项分别对应保留的两个执行批次，按各自套件和原始日志阅读。数据库验证归属下一节的独立数据库批次；结果汇总以实际执行为计数依据。

浏览器测试检查 Float64 位模式、BigInt、NULL/EMPTY、反向 Arc、独立 TypedArray、memory.grow 后结果有效性、缓存隔离、Range/ETag、取消与恢复、队列与字节预算，以及构建后资产的真实加载与绘制。环境为同一 macOS 主机上的三个浏览器引擎。

## 3. 真实数据基准

测试日期：2026-09-28。设备：Apple M4 / 16 GiB / macOS 15.6.1。速度使用 Chromium 145.0.7632.6，Node 测量独立记录。

| 数据集 | 要素 | 坐标位置 | TopoBuf 原始编码 MiB | Brotli MiB | 原始编码完整还原 ms |
|---|---:|---:|---:|---:|---:|
| building，XYZ | 251,014 | 1,534,849 | 38.78 | 15.61 | 140.3 |
| LUCC，XY | 9,384 | 4,345,620 | 64.08 | 40.35 | 147.0 |

读取从内存字节开始，以全部几何数组和属性对象就绪为终点；2 次预热、7 次正式测量取中位数。导出使用 3 次独立进程的中位数，记录输入解析、编码、写出与进程峰值 RSS。

对比格式包括 GeoJSON、严格序列保真的 TopoJSON、带/无空间索引的 FlatGeobuf、原生几何列 GeoArrow IPC 与四种 TopoBuf 压缩模式。两份数据的 GeoArrow 完整还原分别为 62.3 ms、70.5 ms。统一 gzip-6 对照和独立块压缩分别记录，按全量传输与分段访问目标解释。

LUCC 内部占用按实际字段字节核对：坐标 65,615,040 字节，占 TopoBuf 文件的 97.646%；属性、位图及字典合计 423,560 字节。19 个 Chunk 中有 26,175 条共享 Arc，坐标位置净减少 244,680 个（5.63%）。building 的当前分块中共享 Arc 为 0，额外 1,761 个存储坐标来自拆分端点。

详细表格、第三方表示规则与指纹见 [building 报告](benchmarks/BUILDING-2026-09-28.md)、[LUCC 报告](benchmarks/LUCC-2026-09-28.md)；对应 JSON 证据集中在 [基准资料目录](benchmarks/README.md)。

## 4. 0.2.1 修复阶段验证

该阶段使用 Rust 1.92 与独立临时 PostGIS 实例，完成 102 项 Rust 测试、5 项显式执行的数据库测试、40 项 CLI smoke、28 次修复场景调用和 64 组 Python 独立字节往返。

数据库用例覆盖两层 NUMERIC Domain、空/全 NULL PointZ 表、本地 SRID=910001 与 EPSG=4326 的映射、游标和坐标字节往返。实例在回环环境运行，结束后完成清理。

[机器可读汇总](verification/repairs-v021-summary.json) · [Rust 与 Clippy](verification/repairs-v021-quality.log) · [PostGIS](verification/repairs-v021-postgis.log) · [CLI smoke](verification/repairs-v021-smoke.log) · [修复用例](verification/repairs-v021-repairs.log) · [独立字节往返](verification/repairs-v021-lossless.log)

## 5. 资料维护

功能、性能与内部字节占用使用各自的统计口径；所有性能结论绑定数据集、实现版本、硬件与参数。既有原始运行日志和历史格式记录作为溯源资料保留。当前导航、能力说明和真实数据结论通过本文与 [文档目录](README.md) 统一访问。
