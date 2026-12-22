# 验证总览

下文保留 TopoBuf 0.2.2（wire 0.2）及更早版本的回归测试、浏览器验证和真实数据基准。0.3.0-alpha.1 的测试与打包步骤见 [本地预览包](PREVIEW.zh-CN.md)。每条计数都对应右侧链接里的原始日志。

## 1. 验证分类

| 类别 | 覆盖范围 | 文档 |
|---|---|---|
| 坐标与数据保真 | Float64 位模式、六类几何、Schema、属性、CRS、NULL 和 EMPTY | [测试与复现](TESTING.md) |
| 数据库与增量执行 | Domain、空表、源 SRID、游标、Spool、预算与增量输出 | [0.2.1 能力记录](REPAIRS-0.2.1.md) |
| 浏览器运行时 | TS/WASM、三引擎、四种压缩、Range、Worker 与 Buffer 所有权 | [浏览器验证](BROWSER-VERIFICATION.md) |
| 独立 HTTP 协议 | 原生 Range 服务、真实构建产物、版本校验和异常输入 | [协议验证](BROWSER-CONTRACT-VERIFICATION.md) |
| 真实数据基准 | building 和 LUCC 的体积、读取、导出、内存与字节分解 | [基准总览](BENCHMARKS.md) |

## 2. 功能与浏览器执行记录

| 执行批次 | 结果 | 日志或汇总 |
|---|---|---|
| 0.2.2 Rust workspace | 108 项通过 | [Rust 日志](verification/browser-v022-rust.log) |
| 0.2.2 浏览器能力回归 | Chromium、Firefox、WebKit 各 31 项，共 93 项通过 | [汇总 JSON](verification/browser-v022-summary.json) |
| 0.2.2 浏览器交付主套件 | 87 项通过（含开发与生产演示） | [交付记录](verification/browser-v022-completion.json) |
| 0.2.2 独立 HTTP 协议套件 | 39 项通过 | [协议日志](verification/browser-v022-contract.log) |
| CLI smoke 与修复场景 | 40 次与 28 次调用验证通过 | [CLI 日志](verification/browser-v022-cli.log) |
| Python 独立 WKB/EWKB | 64 组逐字节往返通过 | [交付记录](verification/browser-v022-completion.json) |
| Native、WASM、TypeScript 与 Vite | 格式、静态检查和构建通过 | [构建日志](verification/browser-v022-build.log) |

93 项和 87 项来自两次独立保留的 Playwright 执行批次，各自对应自己的汇总与日志。PostGIS 数据库测试记录在下面的 0.2.1 阶段。

浏览器测试均跑在同一台 macOS 主机的三个内核上，核对 Float64 位模式、BigInt、NULL/EMPTY、反向 Arc、独立 TypedArray、`memory.grow` 后的缓冲有效性、缓存隔离、Range/ETag、取消重建、队列与字节预算，以及打包后资产的实际加载与绘制。

## 3. 真实数据基准

测试日期为 2026-09-28，设备为 Apple M4、16 GiB、macOS 15.6.1。浏览器速度测自 Chromium 145.0.7632.6，Node 读数单独记录。

| 数据集 | 要素 | 坐标位置 | TopoBuf 原始编码 MiB | Brotli MiB | 原始编码完整还原 ms |
|---|---:|---:|---:|---:|---:|
| building（XYZ） | 251,014 | 1,534,849 | 38.78 | 15.61 | 140.3 |
| LUCC（XY） | 9,384 | 4,345,620 | 64.08 | 40.35 | 147.0 |

读取耗时从内存字节开始计时，到全部几何数组和属性对象就绪为止，预热 2 次后测量 7 次取中位数。导出耗时取 3 次独立进程的中位数，包含输入解析、编码和写入完成。

对比格式包括 GeoJSON、严格保序的 TopoJSON、带/无空间索引的 FlatGeobuf、原生几何列 GeoArrow IPC 以及四种压缩模式的 TopoBuf。两份数据上 GeoArrow 完整还原最快，分别为 62.3 ms 和 70.5 ms。整文件 gzip-6 对照与独立块压缩分开记录。

LUCC 的字节分解显示，坐标占 65,615,040 字节（97.646%），属性、位图和字典合计 423,560 字节。19 个 Chunk 中共复用 26,175 条 Arc，净减少 244,680 个坐标（5.63%）。building 在当前分块与严格 XYZ 判等下共享 Arc 为 0，反而因路径拆分增加了 1,761 个连接端点。

完整表格、保真细节和哈希见 [building 报告](benchmarks/BUILDING-2026-09-28.md)、[LUCC 报告](benchmarks/LUCC-2026-09-28.md) 和 [基准资料目录](benchmarks/README.md)。

## 4. 0.2.1 修复阶段验证

该阶段使用 Rust 1.92 与临时隔离的 PostGIS 实例，通过 102 项 Rust 测试、5 项数据库测试、40 项 CLI smoke、28 次修复场景调用和 64 组 Python 独立字节往返。

数据库用例覆盖两层 NUMERIC Domain、空表与全 NULL PointZ 表、本地 `SRID=910001` 与 `EPSG=4326` 的映射、游标读取以及坐标字节往返。临时实例仅监听回环地址，测试完已清理。

相关原始记录包括 [机器可读汇总](verification/repairs-v021-summary.json)、[Rust 与 Clippy](verification/repairs-v021-quality.log)、[PostGIS](verification/repairs-v021-postgis.log)、[CLI smoke](verification/repairs-v021-smoke.log)、[修复用例](verification/repairs-v021-repairs.log) 和 [独立字节往返](verification/repairs-v021-lossless.log)。
