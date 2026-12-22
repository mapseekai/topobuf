# building.geojson 五格式基准复现

本目录脚本以只读方式读取 `building.geojson`（251,014 个 XYZ MultiPolygon、1,534,849 个坐标、属性为 `fid` 与 `height`），产物统一写入 `out/benchmark-building/`。

## 准备与运行

运行前需先构建好 CLI 与浏览器 WASM（步骤见 [浏览器运行时](../../docs/BROWSER.md)），并确保 GDAL 包含 FlatGeobuf 与 Arrow 驱动。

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

## 关键约定

- 导出跑 3 次独立进程取中位数（不含 `fsync`）。Node 与 Chromium 预热 2 次后测 7 次，模块加载、WASM 初始化、网络与显式 GC 均在计时外。
- `topojson` 是官方 `topojson-server` 3.0.1 对照输出，`topojson-exact` 是严格保序 XYZ 导出。
- GeoArrow 导出 XYZ 时必须传入 `OGR_ARROW_ALLOW_ALL_DIMS=YES`。TopoBuf 与 Arrow 每批 10,000 个要素。
- 整文件 gzip-6 与独立 Chunk 压缩分开记录，GeoArrow 内部 Zstd 仅测体积与解压保真。

[详细报告](../../docs/benchmarks/BUILDING-2026-09-28.md) · [基准总览](../../docs/benchmarks/README.md) · [机器可读结果](../../docs/benchmarks/data/BUILDING-2026-09-28.json)
