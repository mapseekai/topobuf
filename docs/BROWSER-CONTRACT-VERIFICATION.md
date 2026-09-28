# 浏览器交付与独立协议验证

日期：2026-09-28。项目 `/Users/zhang/code/topobuf`，版本0.2.2，wire0.2。

## 实际执行结果

| 检查 | 结果 |
|---|---|
| Rust workspace | 108 项通过；数据库结果按独立阶段记录 |
| Chromium / Firefox / WebKit 主套件 | 87项通过，含开发与生产演示 |
| 独立 HTTP 服务的浏览器协议套件 | 39项通过 |
| CLI smoke / 修复检查 | 40 / 28项通过 |
| Python独立 WKB/EWKB字节往返 | 64组通过 |
| native fmt / clippy / release | 通过 |
| wasm32目标 clippy / release | 通过 |
| TypeScript构建与Vite生产打包 | 通过 |

数据库结果按 0.2.1 独立隔离实例的执行批次记录。各阶段的计数与日志通过 [验证总览](VERIFICATION.md) 对齐。

## 独立套件

`tests/browser-contract` 使用单独的原生 HTTP 服务实现 Range；测试构建后的JS、真实WASM与bundle后的Worker。输入来自Rust原生编码器，坐标期望以独立u64十六进制数组保存。

```sh
pnpm build:browser
node scripts/build-browser-audit.mjs
pnpm exec playwright test --config playwright.audit.config.ts
```

覆盖四种压缩、Float64 bit pattern、BigInt、缺失/NULL、EMPTY、Metadata、拥有独立内存的结果、关闭WASM后缓冲仍有效、Blob/ArrayBuffer/subarray、Range目标块读取、压缩帧缓存、CRC失败、版本变化、非法范围、无强ETag、受限200回退、取消、解码预算、Worker队列上限、活动任务取消和恢复。

主套件 `pnpm test:browser` 另覆盖六类几何、File、空XYZ、弱ETag、HTTP416/Content-Encoding、超大响应、HTTP超时、Worker字节预算、超过Number安全整数的文件偏移、Canvas以及生产构建资源加载。

## 产物

本地安装包 `out/npm/topobuf-js-0.2.2.tgz` 和 `out/npm/topobuf-worker-0.2.2.tgz` 已生成，WASM产物位于 `packages/topobuf-js/wasm`。二进制大小、SHA-256和原始日志路径见 [机器可读记录](verification/browser-v022-completion.json)。两个包可作为本地 tgz 安装包集成。

[浏览器主测试日志](verification/browser-v022-browser.log)、[独立测试日志](verification/browser-v022-contract.log)、[Rust回归日志](verification/browser-v022-rust.log)、[生产构建日志](verification/browser-v022-build.log)。

测试结果对应本记录的构建、样例和三个浏览器引擎。输出采用 owned TypedArray；WASM 线性内存、JS 输出和 Worker 进程使用分层资源管理。真实数据性能见 [基准总览](BENCHMARKS.md)。
