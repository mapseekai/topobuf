# TopoBuf 0.2.0 无损坐标验证

验证日期为 2026-09-28，环境为 macOS Apple Silicon、Rust 1.92.0。

## 实际结果

| 检查 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 91 项通过，2 个数据库用例默认忽略并单独运行通过 |
| 临时 PostgreSQL 17.10 / PostGIS 3.6.4 | 2 个集成用例通过 |
| Release workspace | 构建通过 |
| CLI smoke | 40 项通过，0 失败 |
| Python 独立 WKB/EWKB CLI 矩阵 | 64 组原始字节往返通过（4 种压缩） |
| 旧有损参数 | `scale` 和 `grid-size` 两项均拒绝 |
| 独立 wire 检查 | XYZ Point 的 24 个坐标字节原样位于 packed `fixed64` 字段 3 |

## 逐位验证范围

`tests/lossless.rs` 共 14 项测试。随机用例生成 20,000 个三维点（60,000 个有限 `f64` 值），在 NONE、Gzip、Brotli、Zstd 下逐位核对 `to_bits`。测试数据包括正负零、1 ULP 相邻值、最小次正规数、有限最大最小值、重复顶点、零长度线段，以及首尾正负零闭合环。

六类几何各自覆盖 XY/XYZ、WKB/EWKB 和大小端。Point 与 LineString 另用 Python `struct` 独立造数据，通过 CLI 转换后再比对源二进制字节。Python 脚本并非完整 TopoBuf 实现，wire 抽查和固定 golden 用来补充验证。

PostGIS 用例以数据库自身的 `ST_AsEWKB` 输出为基准，验证游标、二进制 Spool、TopoBuf 和还原 EWKB 整条路径的坐标位模式与规范化字节。临时实例只监听回环地址，测完后已停止并删除。

## 记录

- [机器可读汇总](../verification/lossless-v02-summary.json)
- [Rust 测试日志](../verification/lossless-v02-tests.log)
- [Clippy](../verification/lossless-v02-clippy.log)
- [PostGIS](../verification/lossless-v02-postgis.log)
- [独立 CLI 矩阵](../verification/lossless-v02-cli.log)
- 固定测试向量位于 `crates/topobuf/tests/fixtures/exact-*-v02.*` 和 `manifest-v02.json`。

## 边界

无损保证覆盖的是受支持的有限 XY/XYZ 有序坐标序列，不包含 JSON 词法格式或源 WKB 封装字节。普通坐标中的 NaN 和 Infinity 以及不支持的几何类型会被拒绝，`POINT EMPTY` 按空几何语义保存。旧的 0.1 量化文件必须从原始权威数据重新导出，无法恢复已经损失的精度。

0.2.0 验证时没有重跑吞吐、峰值内存或跨格式压缩基准。[0.1 历史验证](VERIFICATION-0.1.md) 中的数字不代表 0.2 性能。
