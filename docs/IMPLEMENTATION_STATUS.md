# 实现状态：0.2.2

## 已实现

浏览器TS/WASM列式解码、四种压缩、独立Float64/BigInt TypedArray、HTTP Range与File/Blob、ETag版本检查、有界Worker、取消重建、缓存隔离及Vite Canvas Demo。详见BROWSER.md。

格式规范及单源proto；六种几何XY/XYZ；Chunk局部共享Arc和方向引用；强制Float64位模式无损坐标；原始重复顶点/正负零保留；NULL与EMPTY；列式标量属性、缺失与NULL、字符串字典、64位ID；全局LayerSchema和分块行范围；NONE/Gzip/Brotli/Zstd；Metadata/Chunk/Index CRC32C；尾索引与Read+Seek局部读取；Writer顺序输出；磁盘Spool。

Rust库和CLI支持WKB/EWKB二进制/Hex双向、WKB/EWKB NDJSON双向、GeoJSON/TopoJSON双向、GeoJSON NDJSON输入，以及PostGIS表/视图/只读SQL导出。默认原子输出、不覆盖文件。

具有协议/转换/损坏输入测试、CLI smoke脚本、合成面网格测量示例、显式环境变量启用的隔离PostGIS集成测试。实测结果以VERIFICATION.md为准。

## 0.2.1 修复

高层 Schema/Metadata 及时间戳/Float32/全 NULL 类型往返保真；GeoJSON/TopoJSON/NDJSON 完整上下文、WKT、空 XYZ 和图层顺序；数值属性精度保护；Domain 基础类型递归解析和支持类型空表定义；PostGIS 源 SRID 与权威 CRS 分离；Point+Arc 合计预算；解码成本校验和自适应拆批；逐块 GeoJSON/NDJSON 输出、单要素定位和借用式 WKB 写出。

NDJSON 输出新增 Context 头，单独 EWKB 的 source_srid 不自动当 EPSG。具体接入变更见 [修复记录](REPAIRS-0.2.1.md)。

## 0.2.2 浏览器

新增 Rust WASM 列式解码、@topobuf/js TypeScript SDK 和 @topobuf/worker 有界后端；支持 URL/File/Blob/ArrayBuffer/Uint8Array、四种压缩、Float64Array 与 BigInt 数值列、HTTP Range/ETag、取消/超时、压缩帧 LRU 缓存、Worker 重启和 Canvas 演示。校验与输出不展开 Feature 行对象。详见 [浏览器接入](BROWSER.md)。

## 明确未实现

浏览器编码器、IndexedDB 持久缓存、地图专用适配器、Rust 原生 HTTP 客户端及原生线程调度；空间RTree；自动noding/吸附/几何修复；重投影；M/ZM、GeometryCollection、曲线、TIN；显式Node/Edge/Face网络profile；跨Chunk共享Arc；嵌套JSON/数组/二进制属性；任意精度Decimal wire类型；数据库回写；PostGIS Topology表直接导出；FGB/GPKG/GeoParquet适配；canonical encoding、文件签名；生产规模基准与长期fuzz。

## 坐标契约

所有支持的有限XY/XYZ坐标逐位保留。无scale/grid-size选项；无浮点差分。0.1量化文件明确拒绝，须从原始数据重导。详情见FORMAT.md。

## 不做的隐式处理

不把SRID设置当成重投影；不把NULL几何当成EMPTY；不自动丢弃Z或M；不把网络交叉位置当作连通点；不偷偷修改无效几何；不以JS Number保存超安全范围ID；不把目录范围筛选说成精确空间查询。

## 成熟度

这是新格式首个Rust参考实现，可用于集成验证和数据链路原型。没有发布到crates.io/NPM，没有正式行业标准地位。跨语言实现、长期兼容策略、许可和大规模真实数据验证应在发布前补齐。
