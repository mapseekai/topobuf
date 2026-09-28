"""Build the report from measured JSON, without rerunning or changing timings."""
from pathlib import Path
import json, statistics, hashlib, os, subprocess
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'out/benchmark-building'
read=lambda name:json.loads((OUT/name).read_text())
node={r['format']:r for r in (json.loads(p.read_text()) for p in OUT.glob('*-read.json'))}
browser={r['format']:r for r in read('browser-results.json')}
enc=read('encoding.json'); sizes=read('sizes.json')
baseline=node['original']['canonical_sha256']; summary=[]
for size in sizes:
 name=size['format'];n=node.get(name);b=browser.get(name);e=[r for r in enc if r['format']==name]
 valid=n['canonical_sha256']==baseline if n else None
 if name=='geoarrow-zstd' and (OUT/'geoarrow-zstd-validation.json').exists():
  valid=read('geoarrow-zstd-validation.json')['canonical_sha256']==baseline
 summary.append({**size,'bit_exact':valid,'encode_ms':statistics.median(r['wall_ms'] for r in e),
  'encode_peak_rss_bytes':max(r['peak_rss_bytes'] for r in e),
  'node_read_ms':n['read_ms']['median'] if n else None,'node_view_ms':n['view_ms']['median'] if n else None,
  'node_full_ms':n['full_ready_ms']['median'] if n else None,'node_peak_rss_bytes':n['peak_rss_bytes'] if n else None,
  'browser_view_ms':b['view_ms']['median'] if b else None,'browser_full_ms':b['full_ready_ms']['median'] if b else None})
source=Path(os.environ.get('TOPOBUF_BENCH_SOURCE','/Users/zhang/Desktop/测试数据/building.geojson'))
source_info={'path':str(source),'bytes':source.stat().st_size,'sha256':hashlib.sha256(source.read_bytes()).hexdigest()}
labels={'geojson':'GeoJSON（紧凑）','topojson':'TopoJSON（官方，保真失败）','topojson-exact':'TopoJSON（XYZ 保真）','flatgeobuf':'FlatGeobuf（有索引）','flatgeobuf-noindex':'FlatGeobuf（无索引）','geoarrow':'GeoArrow IPC（无压缩）','geoarrow-zstd':'GeoArrow IPC（内部 Zstd）','topobuf-none':'TopoBuf（无压缩）','topobuf-zstd':'TopoBuf（Zstd）','topobuf-gzip':'TopoBuf（Gzip）','topobuf-brotli':'TopoBuf（Brotli）'}
order=['geojson','topojson-exact','flatgeobuf','flatgeobuf-noindex','geoarrow','geoarrow-zstd','topobuf-none','topobuf-zstd','topobuf-gzip','topobuf-brotli','topojson']
by_name={r['format']:r for r in summary}; rows=[by_name[n] for n in order]
fmt=lambda v: '—' if v is None else f'{v:.2f}'
mib=lambda v: '—' if v is None else f'{v/1048576:.2f}'
lines=['# building.geojson 格式基准报告','', '测试日期：2026-09-28。TopoBuf 0.2.2；wire 0.2。','',
 '## 1. 数据与环境','',f"原始文件：`{source}`；{source_info['bytes']:,} 字节（{mib(source_info['bytes'])} MiB）。",f"SHA-256：`{source_info['sha256']}`。",'','251,014 个 XYZ MultiPolygon；1,534,849 个坐标；251,014 个面、251,014 个环。属性仅 fid、height，fid 唯一。',
 'Apple M4 / 16 GiB / macOS 15.6.1；Node 22.23.1；Chromium 145.0.7632.6；GDAL 3.12.2。',
 '读取库：topojson-client 3.1.0、flatgeobuf 4.5.0、apache-arrow 21.2.0、TopoBuf 0.2.2 TS/WASM。官方 TopoJSON 编码库为 topojson-server 3.0.1。','']
lines += ['## 2. 方法与边界','','不量化、不简化、不重投影，不丢弃 Z。仅移除已明确为 CRS84 的旧式 crs JSON 成员并压紧文本。紧凑 GeoJSON 仍通过原始输入的 Float64 位模式校验。',
 '以 fid 对齐要素，校验几何类型、部件/环边界、顶点次序、各 XYZ 分量位模式、属性键与值。允许 FlatGeobuf 空间索引重排要素；不要求不同编码器采用相同整数物理宽度。',
 'GeoArrow 明确使用原生 geoarrow.multipolygon 的 Arrow IPC FILE，struct x/y/z 均为 Float64，不是 WKB 或 GeoParquet。GDAL 显式启用 OGR_ARROW_ALLOW_ALL_DIMS=YES。',
 '导出 3 次取中位数，含独立进程启动、输入解析、编码与文件写入，不含编译，不执行 fsync。GeoJSON 整理从原始文件开始，其余转换从同一紧凑 GeoJSON 开始。',
 'Node 和 Chromium 各预热 2 次、测量 7 次；GC 在计时之外。解码测试的输入已在内存，WASM 初始化/模块加载/网络下载不计入。',
 '视图准备不等于完整解码：主对比为完整还原全部几何坐标数组和属性对象。各库默认安全校验强度不同，此为实现链路比较，不是格式理论速度比较。',
 'Node 的字节读取是操作系统热缓存 readFileSync；RSS 是独立 Node 进程峰值，包含运行时、输入、WASM、视图和输出，不能当作浏览器内存。',
 '未测试冷盘、首次 WASM 编译、真实网络、地图渲染、GPU、Worker 并行或空间查询。TopoBuf 和 Arrow 每批 10,000 个要素。','',
 '## 3. 体积及浏览器完整还原速度','','单位 MiB=1,048,576 字节；时间为毫秒。','',
 '| 格式 | 文件 MiB | 视图准备 ms | 完整几何+属性 ms | 保真 |','|---|---:|---:|---:|---|']
for r in rows:
 valid={True:'通过',False:'失败',None:'未核对'}[r['bit_exact']]
 lines.append(f"| {labels[r['format']]} | {mib(r['bytes'])} | {fmt(r['browser_view_ms'])} | {fmt(r['browser_full_ms'])} | {valid} |")
lines += ['', 'GeoArrow 内部 Zstd 仅测文件体积与原生解压后的保真，本轮未实现该变体的 JS 解压适配，速度以 — 标记。','',
 '## 4. 相同外部 gzip-6 压缩','','这一表把未压缩格式整个文件 gzip-6，用于全量传输体积对照；不保留普通按文件字节偏移的 Range 访问，不能替代各格式内部的分块压缩。','',
 '| 未压缩基线 | 外部 gzip-6 MiB |','|---|---:|']
for name in ['geojson','topojson-exact','flatgeobuf','flatgeobuf-noindex','geoarrow','topobuf-none']:
 r=by_name[name];lines.append(f"| {labels[name]} | {mib(r['gzip6_bytes'])} |")
lines += ['', '## 5. Node 热缓存读取、完整还原与进程内存','','Node 数据不能与上表 Chromium 时间混合排名。','',
 '| 格式 | 只读字节 ms | 完整几何+属性 ms | 峰值 RSS MiB |','|---|---:|---:|---:|']
for r in rows:
 if r['node_full_ms'] is not None:
  lines.append(f"| {labels[r['format']]} | {fmt(r['node_read_ms'])} | {fmt(r['node_full_ms'])} | {mib(r['node_peak_rss_bytes'])} |")
lines += ['', '## 6. 导出耗时与原生进程峰值内存','','耗时含输入解析与写入，内存是三次独立进程中的最大 RSS，不是只编码阶段的增量。','',
 '| 格式/编码器 | 中位耗时 s | 峰值 RSS MiB |','|---|---:|---:|']
for r in rows:
 lines.append(f"| {labels[r['format']]} | {r['encode_ms']/1000:.3f} | {mib(r['encode_peak_rss_bytes'])} |")
diag=read('topojson-diagnosis.json'); topology=read('topology-stats.json')
lines += ['', '## 7. 正确性与拓扑收益发现','',
 f"官方 topojson-server 3.0.1（quantization=0）共有 {diag['changed']:,} 个要素未通过严格坐标序列校验；其中 {diag['rotatedOnly']:,} 个仅发生环循环移位/反向，{diag['contentChanged']:,} 个在忽略循环移位后仍有 Z 坐标变化。后者 XY 坐标可对齐，属性未变化。",
 '例如 fid=38051 的原始顶点 Z=6，官方转换后的对应顶点变为 Z=3。已检查该版本 equalPoint 只比较 X/Y。这是此转换实现对本数据的保真失败，不代表 TopoJSON 格式只能保存二维。',
 '主表的 TopoJSON（XYZ 保真）使用本项目的严格 XYZ 拓扑构建导出，仍由官方 topojson-client 3.1.0 读取，完整哈希与原始数据一致。',
 f"统一几何+属性校验 SHA-256：`{baseline}`。",'',
 f"当前 TopoBuf 分块结果：{topology['chunks']} 个 Chunk，{topology['arcs']:,} 条 Arc，{topology['arc_references']:,} 次引用，{topology['shared_arcs']} 条 Arc 被多个位置复用。",
 f"输入 {topology['input_vertices']:,} 个坐标位置，实际保存 {topology['stored_vertices']:,} 个，多出 {topology['stored_vertices']-topology['input_vertices']:,} 个拆分连接端点。因此在当前分块和严格 XYZ 判等下，本数据没有共享 Arc 压缩收益。",'',
 '## 8. 结论','',
 '这份建筑数据上，GeoArrow 是最小无压缩体积附近、且完整还原最快的方案。TopoBuf 无压缩仅比 GeoArrow 小约 2.9%，完整还原慢约 2.25 倍；与 FlatGeobuf 的完整还原速度接近。',
 'TopoBuf 自身四种模式中 Brotli 文件最小；Zstd 当前 WASM 解压成本明显，不能把较小的文件等同于更快的内存解码。真实网络总加载时间需要另测。',
 '统一 gzip-6 后 GeoArrow 比 TopoBuf 更小；本数据的 TopoBuf 优势主要来自二进制布局及通用压缩，而不是共享边。',
 '当前 GeoJSON -> TopoBuf CLI 峰值约 1.35–1.41 GiB，属于应优先分析的内存问题。此处仅有进程 RSS，尚未做分配器/堆剖析，不能把各阶段占比当成已确认原因。',
 '结果仅适用于这一数据集、库版本、参数与硬件，不构成通用格式排行榜。产品代码未修改，基准脚本/报告未提交推送。','',
 '## 9. 复现与结果位置','',
 '`benchmarks/building/README.md` 为完整复现说明；`out/benchmark-building/` 包含全部数据产物、逐次计时、日志、保真诊断和汇总。',
 '`crates/topobuf/examples/building_topojson.rs` 仅为 XYZ 保真 TopoJSON 导出的基准辅助入口。','']
text='\n'.join(lines)
(OUT/'report.md').write_text(text)
destination=ROOT/'docs/benchmarks';destination.mkdir(parents=True,exist_ok=True)
(destination/'BUILDING-2026-09-28.md').write_text(text)
complete={'date':'2026-09-28','source':source_info,'baseline_canonical_sha256':baseline,'topobuf_commit':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),'summary':rows,'topology':topology,'topojson_diagnosis':{k:v for k,v in diag.items() if k not in ['examples','changedExamples']},'node':list(node.values()),'browser':list(browser.values()),'encoding':enc}
(OUT/'benchmark-results.json').write_text(json.dumps(complete,ensure_ascii=False,indent=2))
(OUT/'metrics.json').write_text(json.dumps({k:v for k,v in complete.items() if k not in ['node','browser','encoding']},ensure_ascii=False,indent=2))
print(text)
