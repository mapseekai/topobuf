# TopoBuf 0.1 验证记录（历史归档，不代表 0.2）

验证日期为 2026-09-28，环境为 macOS Apple Silicon、Rust/Cargo 1.92、PostgreSQL 17.10 和 PostGIS 3.6.4。所有结果均为本机实测，依赖锁定在 `Cargo.lock`。

## 构建与测试

| 检查 | 实际结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过 |
| `cargo test --workspace` | 75 项常规测试通过，1 项数据库测试默认 ignored |
| 单独启用 PostGIS ignored 测试 | 1 项通过（未计入 75 项） |
| Release workspace 编译 | 通过 |
| CLI smoke | 40 次调用及断言通过（含预期失败路径） |
| Rust WKB 接入示例 | 执行通过 |
| 固定 TopoBuf 测试向量 | 2 个 fixture 解码通过，Python 独立验证容器长度与 CRC32C |

75 项常规测试包含 WKB/EWKB 18 项、往返与拓扑分块 36 项、安全边界 17 项、固定 TopoBuf 向量 2 项和 PostGIS 标识符 2 项。

## 真实数据库验证

在独立临时 PostgreSQL 集群中安装 PostGIS，运行了只读游标集成测试以及 CLI 表模式和 SQL 文件模式导出。测试表含 4 行，分别是两个相邻 Polygon、一个 `POLYGON EMPTY` 和一个 NULL 几何。

验证确认保留了 `SRID=4326`、属性、ID、NULL/EMPTY 区分，以及以字符串形式精确保存的 `numeric(30,8)` 值 `1234567890123456789012.12345678`。表模式输出 2 个 Chunk，校验计数为 4 行。测完后已停止实例并删除临时数据目录。

## 合成基准

样例为 64×64 规则相邻面（4096 个 Feature、EPSG:3857、显式 `scale=1`、单 Chunk）。每种 codec 只跑了一次。encode 包含拓扑构建，decode 还原完整 `Dataset` 并验证语义一致。

| 编码 | 文件字节 | 编码 ms | 解码 ms |
|---|---:|---:|---:|
| TopoBuf None | 115,833 | 5.819 | 2.442 |
| TopoBuf Gzip | 88,005 | 8.600 | 2.501 |
| TopoBuf Brotli | 73,682 | 6.311 | 2.529 |
| TopoBuf Zstd | 102,990 | 3.978 | 1.741 |

同一份数据的紧凑 GeoJSON 为 803,926 字节，GeoJSON 加 Gzip 后为 47,773 字节。

**这个样例上，TopoBuf 的压缩版本全都大于 GeoJSON 加 Gzip。** 规则网格 JSON 的重复度很高，二进制和共享 Arc 未必压得过通用文本压缩。这里也没有测峰值 RSS、真实网络、数据库吞吐、浏览器/WASM 性能或 GB 级生产数据。单次耗时受缓存和顺序影响，只作 0.1 当时的记录参考。

## 原始材料

`docs/verification/` 目录保留了 0.1 的测试日志、数据库结果、基准 JSON 和 golden SHA-256 清单。完整 CLI 调用记录原本输出在本地 `out/smoke-report.json`（不入库）。

当前测试命令见 [TESTING.md](../TESTING.md)，当前能力范围见 [IMPLEMENTATION_STATUS.md](../IMPLEMENTATION_STATUS.md)。
