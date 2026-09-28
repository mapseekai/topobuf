# 浏览器 TS/WASM 验证 · 0.2.2

验证日期：2026-09-28。项目：`/Users/zhang/code/topobuf`，macOS Apple Silicon。格式版本保持 wire 0.2。

## 实际结果

| 检查 | 结果 |
|---|---|
| Rust workspace 测试 | 108 通过 |
| PostGIS 外部数据库测试 | 5 项默认忽略，本轮没有重跑；不计入通过数 |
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

浏览器测试包含直接 WASM 与 Worker、六类 XYZ 几何和独立 XY 样例。DataView/BigUint64 逐位检查坐标，不以近似误差代替。覆盖正负零、1 ULP、次正规数、重复顶点、反向 Arc、NULL/EMPTY、BigInt ID/属性、Float32 字段类型及时间戳。没有将浏览器接口输出展开为 FeatureCollection。

生命周期测试检查：输出数组在 memory.grow、关闭 dataset 和 Worker 后仍可使用；缓存与用户可变数组隔离；任务取消后 Worker 重建；队列/输入字节限额；关闭后待完成 Promise 拒绝。HTTP 测试检查强 ETag、If-Range、范围/长度、200回退、416、损坏CRC、超预算、超时以及大于2^53的文件偏移。

Demo 的开发服务与**实际生产打包后的静态 JS / Worker / WASM**均执行了浏览器加载、解码和绘制，不仅是构建命令成功。

## 记录

- [汇总](verification/browser-v022-summary.json)
- [Playwright JSON](verification/browser-v022-playwright.json)
- [Playwright 日志](verification/browser-v022-playwright.log)
- [Native 检查和测试](verification/browser-v022-native.log)
- [WASM Clippy](verification/browser-v022-wasm-clippy.log)
- [浏览器构建](verification/browser-v022-build.log)
- [CLI 回归](verification/browser-v022-cli.log)

## 边界

这是小型兼容性、位级保真与资源限制回归，不是吞吐、峰值RSS或真实大文件性能基准。没有宣称性能优于其他格式。测试运行于同一 macOS 主机的三个浏览器引擎，不代表已经在 Windows、Android、iOS 上实测。

实现为浏览器解码；没有浏览器编码、纯 TS Protobuf 解码器、IndexedDB、自动空间RTree或地图库适配。包仅在本地 workspace，未发布 npm。所有源代码、构建脚本、参考样例和日志已写入项目。
