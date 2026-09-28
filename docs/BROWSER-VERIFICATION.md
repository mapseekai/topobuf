# 浏览器 TS/WASM 验证 · 0.2.2

验证日期：2026-09-28。项目：`/Users/zhang/code/topobuf`，macOS Apple Silicon。格式版本保持 wire 0.2。

## 实际结果

| 检查 | 结果 |
|---|---|
| Rust workspace 测试 | 108 通过 |
| PostGIS 外部数据库测试 | 5 项由 0.2.1 独立数据库验证记录提供执行结果 |
| cargo clippy（native，all-targets，-D warnings） | 通过 |
| cargo clippy（wasm32-unknown-unknown，-D warnings） | 通过 |
| Rust native release / WASM release | 构建成功 |
| TypeScript 两个包 / Demo 类型检查 | 通过 |
| Vite Demo 生产构建 | 成功 |
| Chromium | 31 项通过 |
| Firefox | 31 项通过 |
| WebKit | 31 项通过 |
| Playwright 总计 | 93 通过，0 失败，0 跳过 |
| CLI smoke | 40 次调用验证通过 |
| CLI repairs | 28 次调用验证通过，包含预期失败 |
| Python 独立 WKB/EWKB 往返 | 64 组逐字节比较通过；四种压缩 |

浏览器测试包含直接 WASM 与 Worker、六类 XYZ 几何和独立 XY 样例。DataView/BigUint64 以位模式相等检查坐标。覆盖正负零、1 ULP、次正规数、重复顶点、反向 Arc、NULL/EMPTY、BigInt ID/属性、Float32 字段类型及时间戳。浏览器接口交付原生列式缓冲区。

生命周期测试检查：输出数组在 memory.grow、关闭 dataset 和 Worker 后仍可使用；缓存与用户可变数组隔离；任务取消后 Worker 重建；队列/输入字节限额；关闭后待完成 Promise 拒绝。HTTP 测试检查强 ETag、If-Range、范围/长度、200回退、416、损坏CRC、超预算、超时以及大于2^53的文件偏移。

Demo 的开发服务与**实际生产打包后的静态 JS / Worker / WASM**均完成浏览器加载、解码与绘制验证。

## 记录

- [汇总](verification/browser-v022-summary.json)
- [Playwright JSON](verification/browser-v022-playwright.json)
- [Playwright 日志](verification/browser-v022-playwright.log)
- [Native 检查和测试](verification/browser-v022-native.log)
- [WASM Clippy](verification/browser-v022-wasm-clippy.log)
- [浏览器构建](verification/browser-v022-build.log)
- [CLI 回归](verification/browser-v022-cli.log)

## 测量范围与数据基准

本批次使用小型样例，检查兼容性、位级保真与资源管理。执行环境为同一 macOS 主机上的 Chromium、Firefox、WebKit。真实数据体积、完整读取与 RSS 使用独立的 [building / LUCC 基准](BENCHMARKS.md) 记录。

交付能力为 TypeScript/WASM 列式解码、HTTP Range、压缩帧缓存和有界 Worker。源码、构建脚本、参考样例和日志随项目保存，可通过 workspace 与本地安装包使用。
