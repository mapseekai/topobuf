# 测试与复现

在项目根目录执行：

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
python3 scripts/smoke.py
python3 scripts/verify_lossless.py
python3 scripts/verify_repairs.py
cargo run --release -p topobuf --example wkb_convert
cargo run --release -p topobuf --example benchmark -- 64
```

`tests/wkb.rs` 的hex golden来自固定坐标和明确的字节布局，不依赖本项目encoder生成所有输入；覆盖XY/XYZ、端序、EWKB SRID、ISO XYZ、六类几何/EMPTY和错误输入。

`tests/roundtrip.rs`覆盖反向共享边、既有节点拆分、不自动求交、跨层共享、四codec、分块schema、64位精度、NULL/EMPTY和缺失属性、TopoJSON XY/Z、坐标逐位保真、Spool及局部读取。

`tests/security.rs`覆盖容器全部截断前缀、逐字节单bit变异、长度/偏移/索引/校验、解压预算、字典展开预算、随机小输入无panic、NULL类型和native CRS JSON往返。

`scripts/smoke.py`启动真正的release CLI完成文件转换、bbox、64位ID、NDJSON图层、端序和覆盖保护；临时文件在结束时清理，JSON记录写入out/smoke-report.json。

## PostGIS集成测试

只对可抛弃、明确授权的PostGIS数据库设置变量，不指向生产库：

```sh
export TOPOBUF_TEST_DATABASE_URL='postgresql://test_user:test_password@127.0.0.1:15432/postgres'
cargo test -p topobuf-postgis -- --ignored --nocapture
```

普通cargo test刻意跳过需要外部数据库的测试；不能把ignored算为通过。实际执行情况见VERIFICATION.md。本次开发使用独立临时PostgreSQL实例，测试后停止并删除，未改用户业务库。

## 基准的解读

benchmark示例生成共享边界的规则面网格，分别测量单次encode/decode，并验证几何和属性一致。encode包含拓扑构建。输出文件体积和单次耗时，不包含峰值RSS、网络开销或生产PostGIS吞吐；不能据此宣称普遍快于Geobuf/FlatGeobuf。

不同格式比较必须控制CRS、无损要求、属性、压缩算法、Chunk大小、是否包含拓扑构建、冷启动/缓存及线程数。Point、复杂道路、行政区、地块和低共享比例数据还需分别评测。

## 0.2 坐标无损测试

`cargo test -p topobuf --test lossless`逐位比较to_bits()；覆盖随机有限Float64、正负零、次正规数、极值、相邻1 ULP、重复顶点、六类几何XY/XYZ及大小端WKB/EWKB。四种压缩均须通过。

历史0.1 golden保留为版本拒绝测试，不能用于宣称0.2支持量化存储。

`python3 scripts/verify_lossless.py`用Python struct独立产生WKB/EWKB，测试Point/LineString、XY/XYZ、两种方言、大小端和四种压缩的64组CLI往返，并要求相同方言/字节序输出与输入字节一致。另检查被移除的有损参数会被拒绝。

## 0.2.1 修复回归

`tests/repairs.rs` 覆盖显式 Schema/Metadata、高精度属性拒绝、空XYZ/WKT、预算拆批、增量读取和回调取消。`scripts/verify_repairs.py` 验证实际CLI上下文和受限物化场景。

`topobuf-postgis/tests/repairs.rs` 创建测试专用表、Domain 和空间参考行，只可运行在可抛弃数据库中；重复执行请换新测试数据库。普通测试的 ignored 不计为通过。

## 浏览器运行时回归（0.2.2）

```sh
pnpm install --frozen-lockfile
pnpm build:browser
pnpm fixtures
pnpm build:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

测试自动选择空闲回环端口，验证三种浏览器引擎、开发服务及构建后的静态资产。Rust browser_transport 测试覆盖不展开 Feature 的校验路径。实际本轮记录见 BROWSER-VERIFICATION.md。
