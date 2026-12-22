# 浏览器 TS/WASM 验证（0.2.2）

验证日期为 2026-09-28，环境为 macOS Apple Silicon，格式版本保持 wire 0.2。

## 实际结果

| 检查 | 结果 |
|---|---|
| Rust workspace 测试 | 108 项通过 |
| PostGIS 外部数据库测试 | 5 项通过（见 0.2.1 独立数据库验证记录） |
| `cargo clippy`（native，all-targets，`-D warnings`） | 通过 |
| `cargo clippy`（`wasm32-unknown-unknown`，`-D warnings`） | 通过 |
| Rust native release 和 WASM release | 构建成功 |
| 两个 TypeScript 包与 Demo 类型检查 | 通过 |
| Vite Demo 生产构建 | 成功 |
| Chromium | 31 项通过 |
| Firefox | 31 项通过 |
| WebKit | 31 项通过 |
| Playwright 总计 | 93 项通过，0 失败，0 跳过 |
| CLI smoke | 40 次调用验证通过 |
| CLI repairs | 28 次调用验证通过（含预期失败） |
| Python 独立 WKB/EWKB 往返 | 64 组逐字节比较通过（覆盖四种压缩） |

浏览器测试覆盖直接 WASM 与 Worker 两种后端、六类 XYZ 几何和独立 XY 样例，使用 `DataView` 和 `BigUint64` 逐位比对坐标：

- **坐标与几何。** 覆盖正负零、1 ULP、次正规数、重复顶点、反向 Arc，以及 NULL 与 EMPTY。
- **属性与类型。** BigInt ID 和属性、Float32 列类型和毫秒时间戳都以原生列式缓冲交付。
- **内存生命周期。** `memory.grow`、关闭 dataset 和 Worker 后输出数组仍有效，缓存与用户可变数组相互隔离。
- **调度与背压。** 取消任务后重建 Worker，队列和输入字节限额生效，关闭后拒绝待完成 Promise。
- **HTTP 协议。** 覆盖强 ETag、`If-Range`、范围与长度校验、200 回退、416、损坏 CRC、超预算、超时和大于 `2^53` 的文件偏移。

Demo 的开发服务和生产打包后的静态 JS、Worker、WASM 都在浏览器里跑通了解码与 Canvas 绘制。

## 记录

- [汇总](verification/browser-v022-summary.json)
- [Playwright JSON](verification/browser-v022-playwright.json)
- [Playwright 日志](verification/browser-v022-playwright.log)
- [Native 检查和测试](verification/browser-v022-native.log)
- [WASM Clippy](verification/browser-v022-wasm-clippy.log)
- [浏览器构建](verification/browser-v022-build.log)
- [CLI 回归](verification/browser-v022-cli.log)

## 测试范围

本批次运行在单台 macOS 主机的三个浏览器内核上，只使用小型样例验证兼容性、位级保真和资源管理。真实大数据的体积、读取耗时和内存占用见 [基准总览](BENCHMARKS.md)。源码、构建脚本、样例和日志都保存在仓库中，包可通过 workspace 或本地 tgz 安装包使用。
