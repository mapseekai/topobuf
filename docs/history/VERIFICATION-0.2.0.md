# TopoBuf 0.2.0 无损坐标验证

验证日期：2026-09-28。当前连接的macOS Apple Silicon主机；Rust 1.92.0；项目 `/Users/zhang/code/topobuf`。

## 实际结果

| 检查 | 结果 |
|---|---|
| cargo fmt --all -- --check | 通过 |
| cargo clippy --workspace --all-targets -- -D warnings | 通过 |
| cargo test --workspace | 91通过；2个数据库用例默认忽略、另行实跑通过 |
| 临时PostgreSQL 17.10 / PostGIS 3.6.4 | 2个集成用例通过 |
| Release workspace | 构建通过 |
| 原有CLI smoke | 40通过，0失败 |
| Python独立WKB/EWKB精确CLI矩阵 | 64组原始字节往返通过，4种压缩 |
| 旧有损参数 | scale / grid-size 两项均拒绝 |
| 独立wire检查 | XYZ Point的24个坐标字节原样位于packed fixed64字段3 |

## 逐位验证范围

`tests/lossless.rs`包含14项测试。其中随机用例生成20,000个三维点（60,000个有限f64坐标值），在NONE/Gzip/Brotli/Zstd下逐位比较to_bits；包含正负零、1 ULP相邻值、最小次正规数、有限最大/最小值、重复顶点、零长度线段和环首尾正负零。

六类几何分别覆盖XY/XYZ、WKB/EWKB、大小端。Point/LineString另由Python struct独立产生输入，调用CLI后比较源二进制字节；不是只让Rust自己的encoder和decoder相互验证。Python脚本不是完整TopoBuf实现；wire抽查与固定golden用于补充验证。

PostGIS用例以数据库自身ST_AsEWKB输出为基准，验证游标/二进制Spool/TopoBuf/还原EWKB链路的坐标位模式与规范化字节。临时实例只监听loopback，已停止并删除；未连接业务数据库。

## 记录

- [机器可读汇总](../verification/lossless-v02-summary.json)
- [Rust测试日志](../verification/lossless-v02-tests.log)
- [Clippy](../verification/lossless-v02-clippy.log)
- [PostGIS](../verification/lossless-v02-postgis.log)
- [独立CLI矩阵](../verification/lossless-v02-cli.log)
- 固定文件：`crates/topobuf/tests/fixtures/exact-*-v02.*`与`manifest-v02.json`。

## 边界

保证受支持有限XY/XYZ的有序坐标序列，不是任意JSON词法/源WKB封装字节归档。NaN/Infinity普通坐标与不支持类型明确拒绝；POINT EMPTY按空几何语义保存。原0.1量化文件必须从权威原始数据重导，不能恢复已经丢失的精度。

本次没有重新运行吞吐、峰值内存或跨格式压缩基准；[0.1历史验证](VERIFICATION-0.1.md)的数字不代表0.2性能。
