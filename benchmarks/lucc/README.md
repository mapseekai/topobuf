# LUCC 格式与空间占用基准

本目录脚本以只读方式读取 `lucc.geojson`，通过独立辅助入口调用 TopoBuf wire 0.2 编解码实现。Node 依赖沿用 `out/benchmark-building/tools`。GeoArrow 使用 Arrow IPC 文件中的原生 XY MultiPolygon 几何列。

## 运行步骤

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

浏览器基准依赖已经构建好的 TopoBuf WASM 和 TypeScript 包，构建步骤见 [浏览器运行时文档](../../docs/BROWSER.md)。生成脚本会读取 `encoding.json` 跳过已完成的步骤，切换输入文件或策略时请换用新的输出目录。

## 验证结果

9,384 个 XY MultiPolygon、4,345,620 个坐标和 25 个属性字段按唯一 `osm_id` 对齐校验，并按实际字节做字段分解。完整数据见 [LUCC 报告](../../docs/benchmarks/LUCC-2026-09-28.md)、[基准总览](../../docs/benchmarks/README.md) 和 [机器可读记录](../../docs/benchmarks/data/LUCC-2026-09-28.json)。
