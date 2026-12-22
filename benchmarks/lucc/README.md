# LUCC 格式与空间占用基准复现

本目录脚本以只读方式读取 `lucc.geojson`（9,384 个 XY MultiPolygon、4,345,620 个坐标与 25 个属性字段），Node 依赖沿用 `out/benchmark-building/tools`。

## 运行步骤

浏览器基准依赖已构建的 WASM 与 TypeScript 包（见 [浏览器运行时](../../docs/BROWSER.md)）。切换输入或策略时请换用新的输出目录。

```sh
cargo build --locked --release -p topobuf --example lucc_encode
export TOPOBUF_BENCH_SOURCE='/path/to/lucc.geojson'
python3 benchmarks/lucc/generate.py
python3 benchmarks/lucc/run_reads.py
python3 benchmarks/lucc/parts.py
node --expose-gc --max-old-space-size=4096 benchmarks/lucc/other_parts.mjs
python3 benchmarks/lucc/finish_runs.py
ogr2ogr --config OGR_ARROW_ALLOW_ALL_DIMS YES -f Arrow \
  out/benchmark-lucc/geoarrow-zstd-verified.arrow \
  out/benchmark-lucc/geoarrow-zstd.arrow \
  -nln lucc -lco FORMAT=FILE -lco GEOMETRY_ENCODING=GEOARROW \
  -lco COMPRESSION=NONE -lco BATCH_SIZE=10000
node --expose-gc --max-old-space-size=4096 benchmarks/lucc/measure.mjs \
  geoarrow out/benchmark-lucc/geoarrow-zstd-verified.arrow \
  out/benchmark-lucc/geoarrow-zstd-validation.json 1
python3 benchmarks/lucc/report.py
```

[LUCC 报告](../../docs/benchmarks/LUCC-2026-09-28.md) · [基准总览](../../docs/benchmarks/README.md) · [机器可读记录](../../docs/benchmarks/data/LUCC-2026-09-28.json)
