# building.geojson 五格式无损基准

本目录脚本通过产品编解码实现运行五格式对比。原始数据只读使用，生成文件、计时和日志统一写入 `out/benchmark-building/`。

## 输入与校验规则

输入为 251,014 个 XYZ MultiPolygon、1,534,849 个坐标，属性为 `fid` 和 `height`。脚本会按这组数据特征做明确断言。

预处理移除已明确为 CRS84 的旧式 `crs` 成员并压紧文本，保留原始坐标精度、维度、几何结构和参考系统。校验按 `fid` 对齐记录，逐位比较坐标以及部件、环、顺序、属性键和值。允许 FlatGeobuf 空间索引重排要素。JSON 属性的物理整数宽度随编码器而定，比较以相同属性值与字段语义为准。

## 准备与运行

运行前需构建好项目 CLI 和浏览器 WASM，并确保 GDAL 包含 FlatGeobuf 与 Arrow 驱动。`wasm-bindgen` 安装步骤见 [浏览器运行时文档](../../docs/BROWSER.md)。

```sh
mkdir -p out/benchmark-building/tools
cp benchmarks/building/dependencies/package*.json out/benchmark-building/tools/
npm ci --prefix out/benchmark-building/tools --ignore-scripts
cargo build --release --locked -p topobuf --example building_topojson
pnpm build:browser
export TOPOBUF_BENCH_SOURCE='/path/to/building.geojson'
python3 benchmarks/building/generate.py
python3 benchmarks/building/generate_exact.py
python3 benchmarks/building/run_reads.py
node benchmarks/building/diagnose_topojson.mjs
node benchmarks/building/browser.mjs
node benchmarks/building/topology_stats.mjs
python3 benchmarks/building/report.py
```

## 计时范围

每项导出跑 3 次独立进程取中位数，从进程启动计至写入返回，不计 `fsync` 落盘耗时。Node 和 Chromium 各自独立测试，预热 2 次后测 7 次，模块加载、WASM 初始化、网络下载和显式 GC 都在计时外。

测试分别记录原生视图准备时间和完整几何与属性对象构建时间。Node 字节读取为热缓存 `readFileSync`，峰值 RSS 包含运行时、输入、WASM、视图和输出。各库沿用各自的默认结构与校验路径。

## 注意事项

- `topojson` 是官方 `topojson-server` 3.0.1 的原始精度输出，严格校验会发现环顺序和部分 Z 值差异，仅作对照保留。
- `topojson-exact` 由本项目按严格 XYZ 和顶点顺序导出，仍用 `topojson-client` 3.1.0 读取。
- GeoArrow 指原生 `geoarrow.multipolygon` 列的 Arrow IPC FILE（`struct` 的 `x`/`y`/`z` 均为 Float64）。GDAL 导出 XYZ 时必须加上 `OGR_ARROW_ALLOW_ALL_DIMS=YES`。
- TopoBuf 和 Arrow 每批 10,000 个要素。FlatGeobuf 同时测有索引和无索引版本。
- 整文件 gzip-6 用于衡量全量传输体积，与独立 Chunk 压缩分开记录。GeoArrow 内部 Zstd 只测体积和原生解压保真。

[详细报告](../../docs/benchmarks/BUILDING-2026-09-28.md) · [基准总览](../../docs/benchmarks/README.md) · [机器可读结果](../../docs/benchmarks/data/BUILDING-2026-09-28.json)
