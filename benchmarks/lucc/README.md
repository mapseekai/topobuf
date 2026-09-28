# LUCC 格式与空间占用基准

输入：`/Users/zhang/Desktop/测试数据/lucc.geojson`。
基准以只读方式使用源数据，通过独立辅助入口调用 TopoBuf wire 0.2 编解码实现。
依赖安装与版本沿用 `out/benchmark-building/tools`。
GeoArrow 使用 Arrow IPC 文件中的原生 XY MultiPolygon 几何列。

## 运行步骤

```sh
cargo build --locked --release -p topobuf --example lucc_encode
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

浏览器基准使用已构建的 TopoBuf WASM/TypeScript 包，准备步骤见 [浏览器文档](../../docs/BROWSER.md)。
生成流程依据 `encoding.json` 恢复已完成的项目；切换输入数据或测试策略时使用新的输出目录。

## 验证结果

9,384 个 XY MultiPolygon、4,345,620 个坐标和 25 个属性字段按唯一 osm_id 对齐。字段分解按实际字节核对，完整结果见 [LUCC 报告](../../docs/benchmarks/LUCC-2026-09-28.md)、[基准总览](../../docs/BENCHMARKS.md) 与 [机器可读记录](../../docs/benchmarks/data/LUCC-2026-09-28.json)。
