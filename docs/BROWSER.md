# TopoBuf Browser Runtime

版本：0.2.2；读取 wire 0.2。浏览器接口是 TypeScript + Rust/WASM 的**列式解码器**，不是把 CLI 或 FeatureCollection 移植到浏览器。原有 Float64 位级无损契约不变。

## 1. 组成

| 模块 | 职责 |
|---|---|
| `crates/topobuf-wasm` | 接收受限长度的目录与 Chunk frame，解压、校验，输出独立 TypedArray |
| `crates/topobuf/src/columnar.rs` | 不展开 Feature/属性行的结构校验器；检查 offset、Arc 拼接、环闭合、属性和预算 |
| `crates/topobuf/src/transport.rs` | 与宿主无关的 Header、Footer、Catalog、Chunk framing/CRC 校验 |
| `packages/topobuf-js` / `@topobuf/js` | URL/Blob/File/ArrayBuffer 读取、Range、目录、BBox 粗筛、压缩帧 LRU、读取并发限制 |
| `packages/topobuf-worker` / `@topobuf/worker` | 有界 Worker 队列、独立 WASM 实例、取消/超时重建、Transferable 输出 |
| `examples/browser-demo` | Vite + TypeScript + Canvas 验证页面，不依赖地图库 |

包尚未发布到 npm；当前通过 pnpm workspace 消费。没有独立纯 TypeScript Protobuf 解码器，TS API 使用同一 Rust WASM 实现。

## 2. 构建和启动

需要 Rust 1.92+、Node.js 22.12+、pnpm。首次准备：

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm fixtures
pnpm demo
```

打开开发服务器输出的地址后，访问 `/examples/browser-demo/`。默认开发端口 5198，可通过 `TOPOBUF_BROWSER_PORT` 修改。测试脚本自动选择空闲回环端口，不停止其他服务。

构建脚本要求 wasm-bindgen CLI 与 Rust crate 的固定版本一致；可以使用 `WASM_BINDGEN` 指定已安装的匹配工具。不要求 wasm-pack。

```sh
pnpm build:demo
pnpm typecheck:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

`pnpm test:browser` 使用已构建的 TS/WASM、参考样例和生产 Demo 文件；完整复现应先运行 `pnpm build:browser && pnpm fixtures && pnpm build:demo`。生产入口在 `examples/browser-demo/dist/examples/browser-demo/index.html`，部署时保留同一 dist 下 assets 的目录关系。

## 3. 基本使用

```ts
import { TopoBufDataset, propertyAt } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';

const pool = new TopoBufWorkerPool({
  size: 2,
  maxQueuedJobs: 16,
  maxInputBytes: 64 * 1024 * 1024,
});
const dataset = await TopoBufDataset.open('/data/parcels.topobuf', {
  backend: pool,
  cacheBytes: 16 * 1024 * 1024,
  maxConcurrentReads: 2,
  maxQueuedReads: 16,
  limits: { maxChunkBytes: 32 * 1024 * 1024 },
});
try {
  console.log(dataset.metadata());
  for (const entry of dataset.queryBBox([116, 39, 117, 40])) {
    const chunk = await dataset.readChunk(entry.position);
    for (const layer of chunk.layers) {
      console.log(layer.name, layer.geometry.offsets, chunk.arcs.coordinates);
      const column = layer.columns.find(c => c.name === 'name');
      if (column && layer.featureCount > 0) {
        console.log(propertyAt(column, 0, chunk.strings));
      }
    }
  }
} finally {
  dataset.close();
  pool.close();
}
```

不传 `backend` 时在当前线程调用 WASM。大块数据建议使用 Worker。`entry.position` 是目录位置，`entry.id` 是 wire Chunk ID，两者不能混用。

`queryBBox` 是在源 CRS 中按 Chunk BBox 的线性粗筛，返回整个相交 Chunk；不是逐要素精确查询、重投影、裁切或空间 RTree。纯 NULL/EMPTY、没有 BBox 的块不在空间查询结果中，仍可按目录位置读取。

顺序读取全部或候选块：

```ts
for await (const chunk of dataset.readChunks({
  bbox: [116, 39, 117, 40],
  signal: controller.signal,
})) {
  consumeChunk(chunk);
}
```

这个生成器一次请求一个块；需要有限并发时可对多个 `readChunk` 调用组合，Dataset 和 Worker 层仍执行各自队列限制。

## 4. 本地输入

```ts
const dataset = await TopoBufDataset.open(file); // File extends Blob，不上传文件
const fromBlob = await TopoBufDataset.open(blob);
const fromBuffer = await TopoBufDataset.open(arrayBuffer);
const fromView = await TopoBufDataset.open(uint8Array);
```

ArrayBuffer/Uint8Array 输入在打开时复制，随后不受调用者修改影响；支持带 byteOffset 的子视图。默认内存文件上限 64 MiB，较大文件优先用 Blob/File 按块 slice。此接口不接受 SharedArrayBuffer。

## 5. ChunkView 和 TypedArray

```text
ChunkView
  id, dimensions, bbox
  strings: string[]
  arcs.offsets: Uint32Array          # 标量 offset，N+1 哨兵
  arcs.coordinates: Float64Array    # 原始 XY 或 XYZ 交错排列
  layers[]
    id, name, geometryType, featureCount
    rowStart: bigint
    validity: Uint8Array
    ids: { type, validity, values }
    geometry: { offsets, partOffsets, polygonOffsets,
                ringOffsets, arcRefs, coordinates }
    columns[]: { name, type, presence, validity, values }
```

几何类型值沿用 wire：1 Point、2 MultiPoint、3 LineString、4 MultiLineString、5 Polygon、6 MultiPolygon。

Point/MultiPoint 的 `geometry.coordinates` 为绝对 Float64，`offsets` 索引点数。线/面的该坐标数组为空，使用 `arcRefs` 索引共享 `chunk.arcs`；不能把 Arc 表误当作已经展开且可直接绘制的 Polygon。

| 几何 | `geometry` 中使用的层次 |
|---|---|
| Point / MultiPoint | offsets → coordinates 的点 |
| LineString | offsets → arcRefs |
| MultiLineString | offsets → partOffsets → arcRefs |
| Polygon | offsets → ringOffsets → arcRefs |
| MultiPolygon | offsets → polygonOffsets → ringOffsets → arcRefs |

Arc 方向：`id = ref >>> 1`，`reverse = (ref & 1) !== 0`。反转按整个坐标元组；拼接时只省略分段产生的一个重复端点，原始重复顶点保留。`visitArc` 提供无需创建坐标对象的遍历辅助函数。

| 字段类型 | JS values |
|---|---|
| BOOL | Uint8Array，0/1 |
| INT32 / UINT32 | Int32Array / Uint32Array |
| INT64 / UINT64 | BigInt64Array / BigUint64Array |
| FLOAT32 / FLOAT64 | Float32Array / Float64Array |
| STRING | Uint32Array，索引 `chunk.strings` |
| TIMESTAMP_MILLIS | BigInt64Array，Unix 毫秒 |

缺失属性由 presence=0 表达，NULL 为 presence=1/validity=0；`propertyAt` 分别返回 undefined/null。几何 validity=0 是 NULL；validity=1、最外层空区间是 EMPTY。空 bitmap 表示全有效。

Metadata 中的全局 featureCount、目录 offset/length、LayerView.rowStart 都是 bigint；不要未经范围检查转换为 Number。`JSON.stringify` BigInt 需要调用方提供 replacer。

## 6. 无损与 Buffer 所有权

权威坐标仍以原始 `u64` 位模式保存在协议中。WASM 输出先复制为 JS 拥有的 BigUint64Array buffer，再以 Float64Array 解释该 buffer。没有 u64→f64 数值强转，没有小数舍入、量化、Float32 坐标、相对原点重建或浮点 Delta。

返回的 TypedArray **不引用 WASM 线性内存**。WASM 后续分配、memory.grow、释放 decoder、关闭 dataset 或终止 Worker，都不应使已交付的数组失效。Worker 通过 Transferable 转移这些独立 ArrayBuffer；需要额外线程转移时可使用 `transferableBuffers(chunk)` 获取去重清单。

这不是全链路零拷贝：输入复制进入 WASM，Protobuf/解压需要内存，输出复制到 JS；避免的是百万级 Feature/Geometry/属性行对象展开，以及脆弱的借用内存指针。数据对象 readonly 限制结构赋值，不使 TypedArray 元素不可变，调用方可以修改自己拥有的输出。

浏览器中的绘图、投影和 GPU 上传属于消费层，可以产生展示坐标，但不能覆盖原始 Float64 缓冲区或把展示结果当成权威数据。

## 7. HTTP Range 部署

打开 URL 时只读取 Footer、16 字节 Header、Metadata prefix 和 Index。读取具体 Chunk 才请求它的 frame。固定头、元数据、索引和 frame 都使用 Rust 校验，不直接信任 HTTP 声明的计数或偏移。

服务应提供：

```http
Accept-Ranges: bytes
ETag: "immutable-content-version"
Access-Control-Expose-Headers: ETag, Content-Range, Content-Length, Accept-Ranges
```

跨域自定义鉴权、If-Range 等请求的 CORS 预检也需要服务配置允许。不要将 cookie/auth header 或文件敏感信息写入公共缓存；接口可通过 `source.headers` 和 `source.credentials` 配置。

默认 Range 模式要求强 ETag，不接受弱 ETag。后续请求带 If-Range，响应必须为206，且 ETag、总长度、Content-Range 必须一致；变化时拒绝混合不同版本，应用重新打开数据集。

初次响应200时允许有界全量回退，默认 `maxFullDownloadBytes = 64 MiB`，读取过程中继续检查实际字节数。已经进入 Range 模式后出现200不会静默接受。HTTP416、截断、长度不符和整文件 Content-Encoding 均明确报错。

仅对外部保证不可变的内容地址，才显式设置 `source.allowUnvalidatedRanges = true`。这会放弃 ETag 提供的跨请求版本校验，不是普遍安全的默认选项。

## 8. Worker、取消与限制

一个 TopoBufWorkerPool 同时服务一个打开的数据集；关闭该数据集后，可复用未 close 的 pool 打开另一个数据集。每个 Worker 拥有独立 WASM 实例，默认2个，最多8个，不无条件使用 hardwareConcurrency。

队列和输入字节数都受限。队列满返回 QUEUE_FULL，预算超限返回 BUDGET；不得依赖无限缓存。默认单 pool 输入字节总预算64 MiB；目录另有固定上限，输出由调用方管理。

取消等待中的任务只移除该任务；取消已经进入同步 WASM 的任务会终止对应 Worker 并重建实例。运行超时也重建 Worker；初始化失败、消息损坏和关闭会拒绝待完成 Promise。调用方输入 frame 不被隐式 detach。

当前线程的同步 WASM 无法被同线程 AbortSignal 在执行中抢占；主线程接口只在执行前检查取消。需要中断计算时使用 Worker。

| 默认配置 | 数值 |
|---|---:|
| 单个解压 Protobuf | 32 MiB |
| WASM 列式内存估算 | 256 MiB |
| 单个 WASM memory 构建上限 | 512 MiB |
| Dataset 并发读取 / 等待队列 | 2 / 16 |
| 压缩帧 LRU | 16 MiB |
| Worker 数量 / 等待任务 | 2 / 16 |
| Worker 输入字节总预算 | 64 MiB |
| HTTP / Worker 单次超时 | 30 秒 |

这些不是整个浏览器页面的硬 RSS 上限。多个 Worker、JS 输出缓存、网络流缓冲和压缩器工作区会叠加；调用方不得无界保留所有 ChunkView。Zstd 浏览器端使用 pure-Rust ruzstd，提前检查 frame window，不依赖外部字典。四种解码 NONE/Gzip/Brotli/Zstd 都有真实浏览器用例。

## 9. 打包和自定义部署

Vite 示例验证了 ESM、module Worker 和 WASM 资源的生产打包。其他构建器需把同版本的生成 glue 和 `.wasm` 一起部署，并支持 module Worker。CSP 根据应用部署允许相关脚本、Worker 和 WebAssembly；不需要 SharedArrayBuffer，因此本实现不强制 COOP/COEP。

```ts
import { initTopoBuf } from '@topobuf/js';
await initTopoBuf({ module_or_path: '/static/topobuf_wasm_bg.wasm' });
```

上例配置当前线程初始化；自定义 Worker 部署可以提供 `workerFactory`，在自定义 Worker entry 初始化同版本 WASM 后使用解码接口。默认 Worker entry 按包相对地址加载生成资产。

## 10. 验证与边界

`tests/browser` 的 Playwright 用例在 Chromium、Firefox、WebKit 执行：Rust 生成六类几何，DataView/BigUint64 逐位比较，覆盖正负零、1 ULP、次正规数、重复顶点、反向 Arc、NULL/EMPTY、BigInt 属性与时间戳、四种压缩、Range/ETag、取消重建、缓存隔离和生产构建。

本版不包含浏览器编码、独立纯 TS 解码器、IndexedDB 持久缓存、自动空间分块、OpenLayers/MapLibre/WebGPU 适配、投影转换、GeometryCollection 或 M/ZM 扩展。也没有宣称吞吐或峰值内存优于其他格式。实际本次结果见 `BROWSER-VERIFICATION.md`。

参考：
- wasm-bindgen TypedArray view 与生命周期：https://wasm-bindgen.github.io/wasm-bindgen/examples/webgl.html
- WebAssembly.Memory.grow：https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/grow
- HTTP Range：https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Range_requests
- ruzstd 0.8.1：https://docs.rs/ruzstd/0.8.1/ruzstd/
