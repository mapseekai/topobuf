from pathlib import Path
import json,statistics,hashlib,subprocess
ROOT=Path(__file__).resolve().parents[2];OUT=ROOT/'out/benchmark-lucc'
load=lambda n:json.loads((OUT/n).read_text())
info=load('input.json');sizes=load('sizes.json');native=load('node-results.json');browser=load('browser-results.json');encoding=load('encoding.json')
baseline=next(r['canonical_sha256'] for r in native if r['format']=='original')
compressed=load('geoarrow-zstd-validation.json')
assert compressed['canonical_sha256']==baseline
assert hashlib.file_digest(Path(info['source']).open('rb'),'sha256').hexdigest()==info['sha256']
rows=[]
for row in sizes:
    name=row['format'];n=next((r for r in native if r['format']==name),None);b=next((r for r in browser if r['format']==name),None)
    e=[r for r in encoding if r['format']==name]
    rows.append({**row,'MiB':row['bytes']/1048576,'gzip6_MiB':row['gzip6_bytes']/1048576,
        'browser_view_ms':b['view_ms']['median'] if b else None,'browser_full_ms':b['full_ready_ms']['median'] if b else None,
        'node_read_ms':n['read_ms']['median'] if n else None,'node_full_ms':n['full_ready_ms']['median'] if n else None,
        'node_peak_rss_MiB':n['peak_rss_bytes']/1048576 if n else None,
        'encode_ms':statistics.median(r['wall_ms'] for r in e),'encode_peak_rss_MiB':max(r['peak_rss_bytes'] for r in e)/1048576,
        'bit_exact':n['canonical_sha256']==baseline if n else name=='geoarrow-zstd'})
summary={'date':'2026-09-28','input':info,'version':'0.2.2','commit':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),'canonical_sha256':baseline,
    'formats':rows,'topobuf_parts':load('topobuf-parts.json'),'other_parts':load('other-parts.json'),'topojson_diagnosis':load('topojson-diagnosis.json'),
    'environment':{'cpu':'Apple M4','ram_GiB':16,'os':'macOS 15.6.1','node':'22.23.1','chromium':browser[0]['browser'],'gdal':'3.12.2'},
    'method':{'warmups':2,'read_repeats':7,'encode_repeats':3,'geoarrow':'native multipolygon XY float64 Arrow IPC FILE, batch size 10000','coordinate_policy':'No quantization, reprojection, simplification or precision reduction','topobuf_input_coordinate_limit':8000000,'topobuf_chunk_coordinates':250000,'compressed_arrow_read_timing':None,'original_unchanged':True}}
(OUT/'summary.json').write_text(json.dumps(summary,ensure_ascii=False,indent=2))
print(json.dumps({'formats':rows,'topobuf_parts':summary['topobuf_parts']['categories'],'topology':summary['topobuf_parts']['topology'],'diagnosis':summary['topojson_diagnosis']},ensure_ascii=False,indent=2))
names={'geojson':'GeoJSON（紧凑）','topojson':'TopoJSON（官方，环顺序改变）','topojson-exact':'TopoJSON（严格序列保真）','flatgeobuf':'FlatGeobuf（有索引）','flatgeobuf-noindex':'FlatGeobuf（无索引）','geoarrow':'GeoArrow IPC（无压缩）','geoarrow-zstd':'GeoArrow IPC（内部 Zstd）','topobuf-none':'TopoBuf（无压缩）','topobuf-zstd':'TopoBuf（Zstd）','topobuf-gzip':'TopoBuf（Gzip）','topobuf-brotli':'TopoBuf（Brotli）'}
order=['geojson','topojson-exact','flatgeobuf','flatgeobuf-noindex','geoarrow','geoarrow-zstd','topobuf-none','topobuf-zstd','topobuf-gzip','topobuf-brotli','topojson']
byname={r['format']:r for r in rows};fmt=lambda n:'—' if n is None else f'{n:.2f}'
text=[f'# lucc.geojson 格式与内部占用实测报告\n\n测试日期：2026-09-28。TopoBuf 0.2.2，wire 0.2。\n',
 f"## 1. 数据和环境\n\n源文件：`{info['source']}`；{info['bytes']:,} 字节（{info['bytes']/1048576:.2f} MiB）。\n\n9,384 个 XY MultiPolygon，4,345,620 个坐标位置，9,384 个面、91,024 个环。25 个属性字段，其中 osm_id、type、other_tags 有非空值，其余22个全为NULL。\n\nSHA-256：`{info['sha256']}`。原文件未修改。\n\nApple M4 / 16 GiB / macOS 15.6.1；Node 22.23.1、Chromium 145.0.7632.6、GDAL 3.12.2。使用与 building 基准相同的依赖安装：topojson-server 3.0.1、topojson-client 3.1.0、flatgeobuf 4.5.0、apache-arrow 21.2.0。\n",
 '## 2. 测试方法\n\n不量化、不简化、不重投影、不修改坐标序列。紧凑 GeoJSON 仅压紧文本并移除已明确为CRS84的旧式crs成员。按唯一字符串osm_id对齐要素，校验XY Float64位模式、部件及环边界、顶点顺序、属性键和属性值。\n\nTopoBuf默认GeoJSON输入上限为400万个坐标，本数据超过该限制；仅基准辅助入口显式改为800万个，单Chunk目标仍为250,000坐标/10,000要素。严格TopoJSON的全局构建额外使用256 MiB protobuf和2 GiB解码预算。产品实现与协议未修改。\n\nGeoArrow使用原生geoarrow.multipolygon、Float64 XY、Arrow IPC FILE、BATCH_SIZE=10000，不是WKB或GeoParquet。FlatGeobuf分别生成有/无空间索引版本。\n\n解码预热2次、测量7次取中位数；输入字节已经在内存，排除网络、首次WASM初始化、渲染。主速度指标为完整生成所有坐标数组与属性对象。格式视图准备工作不同，不能直接当成等价完整解码。Node字节读取为操作系统热缓存，RSS为独立进程峰值，不是浏览器内存。导出执行3次取中位数，含输入解析/写入/进程启动、不含编译，不执行fsync。\n',
 '## 3. 文件体积与浏览器速度\n\nMiB = 1,048,576字节，速度单位ms。\n\n| 格式 | 文件 MiB | 视图准备 ms | 完整几何＋属性 ms | 严格保真 |\n|---|---:|---:|---:|---|']
for name in order:
 r=byname[name];text.append(f"| {names[name]} | {r['MiB']:.2f} | {fmt(r['browser_view_ms'])} | {fmt(r['browser_full_ms'])} | {'通过' if r['bit_exact'] else '环顺序变化'} |")
text.append('\nGeoArrow内部Zstd仅测体积并经GDAL解压后校验保真，未测该压缩变体的浏览器读取时间。原始133 MB GeoJSON不是紧凑文本基线。\n\n## 4. 统一整文件 gzip-6\n\n此表均从未压缩文件整文件gzip，不能保持原文件字节偏移的Range读取；不同于独立Chunk压缩。\n\n| 格式 | gzip-6 MiB |\n|---|---:|')
for name in ['geojson','topojson-exact','flatgeobuf','flatgeobuf-noindex','geoarrow','topobuf-none']:text.append(f"| {names[name]} | {byname[name]['gzip6_MiB']:.2f} |")
text.append('\n## 5. TopoBuf内部逐字节分解\n\n以无压缩文件为准，字段标记、长度前缀、容器头、元数据与索引均计入。下面各项严格相加等于文件长度；不能把压缩后的总字节数按这些比例分摊成实际压缩占用。\n\n| 部分 | 字节 | MiB | 占比 |\n|---|---:|---:|---:|')
c=summary['topobuf_parts']['categories'];total=summary['topobuf_parts']['file_bytes']
labels={'coordinates':'原始Float64坐标','arc_offsets':'Arc offsets','geometry_offsets':'几何层级offsets','arc_references':'Arc方向引用','property_values':'属性值/字典索引','property_bitmaps':'属性存在性/NULL位图','dictionary_utf8':'字符串字典UTF-8'}
for k,label in labels.items():text.append(f'| {label} | {c[k]:,} | {c[k]/1048576:.4f} | {c[k]/total*100:.3f}% |')
other=total-sum(c[k] for k in labels);text.append(f'| 元数据、分块头、索引和其余协议开销 | {other:,} | {other/1048576:.4f} | {other/total*100:.3f}% |')
text.append(f'| 合计 | {total:,} | {total/1048576:.4f} | 100% |')
text.append('\n## 6. 其他格式的未压缩内部占用\n\nJSON坐标/属性是实际序列化子树字节，包含标点与键名；二进制坐标是Float64载荷。GeoArrow属性包含值、offset与位图；TopoBuf属性包含值、位图和共享字符串字典。结构与索引列为其余字节，均严格加总。\n\n| 格式 | 坐标 MiB | 属性 MiB | 结构/引用/索引等 MiB | 合计 MiB |\n|---|---:|---:|---:|---:|')
for r in summary['other_parts']:
 if r['format']=='topojson':continue
 p=r['parts'];co=p.get('coordinates_json',p.get('coordinate_values',0));pr=p.get('properties_json',p.get('property_blob',p.get('property_values',0)+p.get('property_offsets',0)+p.get('property_validity',0)))
 text.append(f"| {names[r['format']]} | {co/1048576:.4f} | {pr/1048576:.4f} | {(r['bytes']-co-pr)/1048576:.4f} | {r['bytes']/1048576:.4f} |")
co=c['coordinates'];pr=c['property_values']+c['property_bitmaps']+c['dictionary_utf8'];text.append(f'| TopoBuf（无压缩） | {co/1048576:.4f} | {pr/1048576:.4f} | {(total-co-pr)/1048576:.4f} | {total/1048576:.4f} |')
t=summary['topobuf_parts']['topology'];saved=info['vertices']-t['stored_arc_vertices']
text.append(f"\n## 7. 共享拓扑收益\n\n共 {t['chunks']} 个Chunk、{t['arcs']:,} 条Arc、{t['arc_references']:,} 次引用；其中 {t['shared_arcs']:,} 条Arc被重复使用。输入 {info['vertices']:,} 个坐标，实际保存 {t['stored_arc_vertices']:,} 个，减少 {saved:,} 个（{saved/info['vertices']*100:.2f}%）。这是当前输入顺序分块与严格位模式判等的结果，不代表全局最优拓扑。\n\n坐标载荷占总文件 {c['coordinates']/total*100:.2f}%；属性值、NULL位图与字典合计仅 {pr/1048576:.4f} MiB。属性和封装不是当前主要体积来源。\n")
text.append('## 8. 数据保真\n\n官方TopoJSON有2,411个要素发生环循环移位或反向；排除这些变化后，未发现坐标值、几何部件数量或属性值改变。它不满足本项目严格的有序坐标序列契约，但不能称为数值精度丢失。本报告另给出保留原始顺序的TopoJSON版本，其通过完整指纹校验。\n\nFlatGeobuf JS读者对未存储的NULL属性不生成键；测试适配器依据文件声明的字段Schema补为NULL，再与输入包含的25个键比较。这是字段空值表示的转换，不修改坐标。修正后两个FlatGeobuf版本均通过。\n\n其余主表格式通过坐标、结构及属性指纹校验。统一指纹：`'+baseline+'`。\n')
text.append('## 9. Node与导出补充指标\n\nNode时间不可与Chromium混排；导出峰值包括完整解析，不是单纯编码增量。\n\n| 格式 | Node字节读取 ms | Node完整还原 ms | Node峰值 MiB | 导出 s | 导出峰值 MiB |\n|---|---:|---:|---:|---:|---:|')
for name in order:
 r=byname[name];text.append(f"| {names[name]} | {fmt(r['node_read_ms'])} | {fmt(r['node_full_ms'])} | {fmt(r['node_peak_rss_MiB'])} | {r['encode_ms']/1000:.3f} | {r['encode_peak_rss_MiB']:.2f} |")
text.append('\n## 10. 结论与边界\n\n这份LUCC数据中，TopoBuf未压缩最小，但统一gzip后，序列保真的TopoJSON约30.58 MiB、GeoJSON约33.65 MiB，均小于TopoBuf约47.91 MiB。TopoBuf有共享Arc收益，不过净坐标减少仅5.63%。没有证据支持它在该数据上的压缩率最佳。\n\n完整浏览器还原以GeoArrow最快（70.5ms），FlatGeobuf其次，TopoBuf无压缩147ms；TopoBuf的内部解压明显增加总耗时。真实网络下载、首次WASM编译、Worker并行、GPU与地图绘制未测试。不同读者的结构校验强度不同，这是当前实现链路比较而非格式理论排名。\n\n当前优化应关注坐标的可逆无损编码和解压/解码路径；不应为缩小体积引入量化、舍入或删点。即使完全去掉当前字典与属性，节省也不足1%。\n\n结果只代表此文件、当前分块策略、依赖和硬件。原始数据及产品代码未修改；新增测试脚本、基准辅助入口和报告，尚未提交推送。\n\n## 11. 复现与资料\n\n脚本：`benchmarks/lucc/`；原始计时与数据产物：`out/benchmark-lucc/`；报告：`docs/benchmarks/LUCC-2026-09-28.md`。文件体积与内部开销参考定义：https://protobuf.dev/programming-guides/encoding/ 。GeoArrow生成配置：https://gdal.org/en/stable/drivers/vector/arrow.html 。\n')
report='\n'.join(text)+'\n';dest=ROOT/'docs/benchmarks/LUCC-2026-09-28.md';dest.parent.mkdir(exist_ok=True);dest.write_text(report)
(OUT/'REPORT.md').write_text(report)
print('REPORT_SAVED',dest)
