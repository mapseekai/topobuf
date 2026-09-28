> 当前浏览器运行时版本为0.2.2，本轮记录见 [BROWSER-VERIFICATION.md](BROWSER-VERIFICATION.md)。下文保留0.2.1修复阶段的历史验证结果。

# TopoBuf 0.2.1 修复验证

日期：2026-09-28。实际执行位置：`/Users/zhang/code/topobuf`，连接的 macOS Apple Silicon 主机，Rust 1.92 工具链。此次修复保留 FLOAT64_BITS 坐标契约，wire version 为 0.2。

## 实际执行结果

| 检查 | 结果 |
|---|---|
| cargo fmt --all -- --check | 通过 |
| cargo clippy --workspace --all-targets -- -D warnings | 通过 |
| cargo test --workspace | 102 项通过；5 项数据库测试默认 ignored |
| 独立临时 PostGIS 数据库 | 5 项显式执行并通过，不计入上面的102项 |
| cargo build --release --workspace --locked | 通过，CLI版本0.2.1 |
| 原有 CLI smoke | 40 项通过 |
| 新增 CLI 修复场景 | 28 次命令验证通过，含预期失败路径 |
| Python 独立 WKB/EWKB 输入 | 64 组精确字节往返通过 |
| 有损控制拒绝 | scale、grid-size 两项均拒绝 |

## 验证内容

新增11个Rust修复回归覆盖显式Schema与Metadata、时间戳/Float32/全NULL列、空XYZ和WKT、普通JSON与TopoJSON的完整上下文、精度舍入拒绝、Point+Arc预算、自适应拆批、增量读取及回调取消。既有坐标正负零、1 ULP、随机有限位模式、重复顶点等测试仍通过。

数据库使用本次专门创建的独立实例和新测试数据库，验证两层NUMERIC Domain、空/全NULL PointZ表、自定义本地SRID910001到EPSG4326映射，并重新执行原有游标与坐标字节回归。数据库实例已停止、目录已删除，未连接用户业务数据库。

CLI修复回归实际比较普通GeoJSON和GeoJSON NDJSON的元数据；检查Context头往返、空XYZ拓扑、失败时保留原输出、自定义SRID、显式EPSG赋值及有限物化预算下的逐块输出。

## 日志

完整机器可读结果：[repairs-v021-summary.json](verification/repairs-v021-summary.json)。

- [格式、Clippy与完整Rust测试](verification/repairs-v021-quality.log)
- [真实PostGIS测试](verification/repairs-v021-postgis.log)
- [原有CLI用例](verification/repairs-v021-smoke.log)
- [新增CLI用例](verification/repairs-v021-repairs.log)
- [独立字节往返](verification/repairs-v021-lossless.log)
- [Release构建](verification/repairs-v021-release.log)

修复前源码备份位于 `/tmp/topobuf-fixes-5vfdccnb/before.tar.gz`；这是本机临时备份，不是持久版本仓库。源码未提交、推送或发布。

## 边界

本轮没有重新测量编码吞吐、峰值RSS或跨格式压缩率，不沿用旧版本数字作为新版本性能结果。写出前增加解码验证会产生额外工作量，换取预算与结构的一致性。

逐块输出仍保留索引、Metadata和当前Chunk，预算不是硬性RSS限额。TopoJSON需要全局物化；PostGIS输入仍为两遍Spool。GeometryCollection、M/ZM、TS/WASM、HTTP、RTree及专用无损压缩优化仍属后续范围。

历史坐标无损验证保留在 [0.2.0记录](history/VERIFICATION-0.2.0.md)，具体问题闭环见 [修复记录](REPAIRS-0.2.1.md)。
