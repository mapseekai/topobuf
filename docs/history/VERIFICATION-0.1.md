# Historical 0.1 verification — not a 0.2 result

# 验证记录

验证日期：2026-09-28。环境：macOS Apple Silicon；Rust/Cargo 1.92；PostgreSQL 17.10；PostGIS 3.6.4。

本记录来自本机实际执行，不是预期结果。依赖版本锁定在 Cargo.lock。

## 构建与测试

| 检查 | 实际结果 |
|---|---|
| cargo fmt --all -- --check | 通过 |
| cargo clippy --workspace --all-targets -- -D warnings | 通过 |
| cargo test --workspace | 75项常规测试通过；1项外部数据库测试默认ignored |
| 单独启用PostGIS ignored测试 | 1项执行通过，并非计入常规75项 |
| Release workspace编译 | 通过 |
| CLI smoke | 40次CLI调用及相应断言通过，包含预期失败路径 |
| Rust WKB接入示例 | 执行通过 |
| 固定TopoBuf测试向量 | 2个fixture解码通过，Python独立验证容器长度和CRC32C |

常规测试组成：WKB/EWKB 18项、往返/拓扑/分块36项、安全边界17项、固定TopoBuf向量2项、PostGIS标识符2项。

## 真实数据库验证

在独立临时PostgreSQL集群中安装PostGIS扩展，执行只读游标集成测试，以及CLI表模式和SQL文件模式导出。表含两个相邻Polygon、一个POLYGON EMPTY、一个NULL几何，共4行。

验证SRID=4326、属性、ID、NULL/EMPTY区别，以及numeric(30,8)值1234567890123456789012.12345678以字符串精确保留。表模式输出2个Chunk，校验计数为4行。数据库测试实例已停止，临时数据目录已删除；没有连接或修改用户业务数据库。

## 合成基准

64×64规则相邻面，共4096个Feature，EPSG:3857，显式scale=1，单Chunk。每种codec只测量一次；encode包含拓扑构建，decode物化完整Dataset并验证语义一致。

| 编码 | 文件字节 | 编码ms | 解码ms |
|---|---:|---:|---:|
| TopoBuf None | 115,833 | 5.819 | 2.442 |
| TopoBuf Gzip | 88,005 | 8.600 | 2.501 |
| TopoBuf Brotli | 73,682 | 6.311 | 2.529 |
| TopoBuf Zstd | 102,990 | 3.978 | 1.741 |

同一合成数据的紧凑GeoJSON为803,926字节，GeoJSON+Gzip为47,773字节。

**这个样例中，TopoBuf各压缩版本均没有小于GeoJSON+Gzip。** 二进制和共享Arc不能保证比通用压缩后的文本更小；规则网格JSON重复性很高，当前Arc/索引布局仍有优化空间。不得据此宣称TopoBuf压缩率普遍优于Geobuf、FlatGeobuf或其他格式。

没有测量峰值RSS、真实网络、数据库吞吐、浏览器/WASM性能；也没有完成生产GB级数据、全平台或独立多语言codec互通验证。单次耗时受缓存和执行顺序影响，不是稳定性能承诺。

## 可复查材料

`verification/`保存测试日志、数据库结果、基准JSON和golden SHA-256清单。完整CLI调用记录在out/smoke-report.json；out目录属于可再生本地输出，不进入版本控制。

所有测试和复现命令见TESTING.md；功能范围见IMPLEMENTATION_STATUS.md。
