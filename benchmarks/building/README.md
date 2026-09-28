# building.geojson 五格式无损基准

此目录通过独立测试脚本调用产品编解码实现。原始数据保留在本地，生成文件、计时和日志写入 `out/benchmark-building/`。

## 输入及口径

本轮输入为 251,014 个 XYZ MultiPolygon，1,534,849 个坐标，属性 fid/height。脚本按这份数据集的类型、数量和字段执行明确断言。
紧凑文本整理将已明确的旧式 CRS84 成员移出标准 JSON，坐标精度、维度、几何结构与参考系统保持输入值。
按 fid 对齐记录；逐位校验坐标及部件、环、坐标顺序，同时校验属性键和值。FlatGeobuf 索引会改变要素顺序。
JSON 的属性物理类型由编码器推断，整数宽度按实现选择；比较基准以相同属性值及字段语义为准。

## 准备

需要项目 CLI 与浏览器 WASM 已构建，GDAL 包含 FlatGeobuf/Arrow 驱动。参考 [浏览器构建说明](../../docs/BROWSER.md) 安装匹配的 wasm-bindgen。

```sh
mkdir -p out/benchmark-building/tools
cp benchmarks/building/dependencies/package*.json out/benchmark-building/tools/
npm ci --prefix out/benchmark-building/tools --ignore-scripts
cargo build --release --locked -p topobuf --example building_topojson
pnpm build:browser
export TOPOBUF_BENCH_SOURCE='/Users/zhang/Desktop/测试数据/building.geojson'
python3 benchmarks/building/generate.py
python3 benchmarks/building/generate_exact.py
python3 benchmarks/building/run_reads.py
node benchmarks/building/diagnose_topojson.mjs
node benchmarks/building/browser.mjs
node benchmarks/building/topology_stats.mjs
python3 benchmarks/building/report.py
```

## 计时范围

每项导出独立进程执行 3 次，报告中位数，计时从已构建程序的进程启动开始，到输入解析、编码及写入返回结束；磁盘持久化屏障位于统计区间之外。
Node 与 Chromium 分别测试，模块加载/WASM 初始化/网络下载均在解码计时之外。2 次预热后记录 7 次，显式 GC 在计时区间之外。
视图建立与完整 Feature 几何/属性物化分别计时。GeoJSON 解析已经产生 Feature 对象；Arrow/FGB/TopoBuf 交付各自原生视图，以完整物化终点比较对象还原速度。
Node 字节读取使用操作系统热缓存 readFileSync。Node 进程峰值 RSS 包含运行时、输入、WASM、视图和输出，按独立进程指标解释。
所有性能结果都是所记录库版本和默认安全检查路径的实测；不同库的结构/CRC 校验强度不相同。
本批次性能统计覆盖热缓存读字节、预初始化后的单线程内存解码和完整导出。

## 特别说明

`topojson` 为官方 topojson-server 3.0.1 原始精度输出，严格验收发现环顺序和部分 Z 坐标差异，作为表示差异对照保留。
`topojson-exact` 为本项目保持 XYZ 与顶点顺序的非量化 TopoJSON 编码，读取仍用 topojson-client 3.1.0。
GeoArrow 指原生 `geoarrow.multipolygon` 列的 Arrow IPC FILE（struct x/y/z，Float64）。
GDAL 写 XYZ 时显式使用 `OGR_ARROW_ALLOW_ALL_DIMS=YES`；本次验证全部 Z 坐标逐位保留。
TopoBuf 与 Arrow 每批 10,000 个要素；FGB 同时测试有/无空间索引。
统一 gzip-6 以整文件外部压缩比较全量传输体积；独立块压缩则按目录分段访问，二者分别报告。
GeoArrow 内部 Zstd 版本的本轮统计范围为文件体积及原生解压后的保真。

[详细报告](../../docs/benchmarks/BUILDING-2026-09-28.md) · [两份数据对比](../../docs/BENCHMARKS.md) · [机器可读结果](../../docs/benchmarks/data/BUILDING-2026-09-28.json)
