# 浏览器交付与独立协议验证

验证日期为 2026-09-28，版本 0.2.2，wire 0.2。

## 实际执行结果

| 检查 | 结果 |
|---|---|
| Rust workspace | 108 项通过 |
| Chromium、Firefox、WebKit 主套件 | 87 项通过（含开发与生产演示） |
| 独立 HTTP 服务的浏览器协议套件 | 39 项通过 |
| CLI smoke / 修复检查 | 40 项与 28 项通过 |
| Python 独立 WKB/EWKB 字节往返 | 64 组通过 |
| native fmt、clippy 与 release | 通过 |
| `wasm32` 目标 clippy 与 release | 通过 |
| TypeScript 构建与 Vite 生产打包 | 通过 |

数据库验证结果沿用 0.2.1 隔离实例的独立执行记录。各批次计数与日志的对应关系见 [验证总览](VERIFICATION.md)。

## 独立套件

`tests/browser-contract` 启动一个独立的原生 HTTP Range 服务，测试构建后的 JS、真实 WASM 和打包后的 Worker。输入由 Rust 原生编码器生成，期望坐标以独立的 `u64` 十六进制数组保存。

```sh
pnpm build:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

该套件主要覆盖以下场景：

- **数据与保真。** 覆盖四种压缩、Float64 位模式、BigInt、缺失与 NULL、EMPTY 和 Metadata。
- **内存与输入源。** 返回独立拥有的内存，关闭 WASM 后缓冲仍有效，支持 Blob、ArrayBuffer 和 subarray。
- **HTTP Range 与容错。** 覆盖按目标块发起 Range、压缩帧缓存、CRC 失败、版本变化、非法范围、缺少强 ETag 和受限的 200 回退。
- **资源与取消。** 覆盖取消请求、解码预算、Worker 队列上限、取消运行中任务以及实例重建恢复。

主套件 `pnpm test:browser` 另外覆盖六类几何、`File` 输入、空 XYZ、弱 ETag、HTTP 416、`Content-Encoding`、超大响应、HTTP 超时、Worker 字节预算、超过 `Number` 安全整数的文件偏移、Canvas 绘制和生产构建资源加载。

## 产物

本地安装包 `out/npm/topobuf-js-0.2.2.tgz` 和 `out/npm/topobuf-worker-0.2.2.tgz` 已生成，WASM 产物位于 `packages/topobuf-js/wasm`。文件大小、SHA-256 和日志路径见 [机器可读记录](verification/browser-v022-completion.json)。两个包都可以直接作为本地 tgz 安装。

相关原始日志包括 [浏览器主测试](verification/browser-v022-browser.log)、[独立协议测试](verification/browser-v022-contract.log)、[Rust 回归](verification/browser-v022-rust.log) 和 [生产构建](verification/browser-v022-build.log)。

真实数据集上的性能与体积数据见 [基准总览](BENCHMARKS.md)。
