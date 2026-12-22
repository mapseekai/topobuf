# TopoBuf Browser Runtime

版本：0.3.0-alpha.1；读取 wire 0.2。浏览器接口是 TypeScript + Rust/WASM 的**列式解码器**，以原始精度坐标、共享 Arc 和属性列向消费层交付数据。

## 1. 组成

| 模块 | 职责 |
|---|---|
| `crates/topobuf-wasm` | 接收受限长度的目录与 Chunk frame，解压、校验，输出独立 TypedArray |
| `crates/topobuf/src/columnar.rs` | 直接检查列式结构、offset、Arc 拼接、环闭合、属性和预算 |
| `crates/topobuf/src/transport.rs` | 与宿主无关的 Header、Footer、Catalog、Chunk framing/CRC 校验 |
| `packages/topobuf-js` / `@topobuf/js` | URL/Blob/File/ArrayBuffer 读取、Range、目录、BBox 粗筛、压缩帧 LRU、读取并发限制 |
| `packages/topobuf-worker` / `@topobuf/worker` | 有界 Worker 队列、独立 WASM 实例、取消/超时重建、Transferable 输出 |
| `examples/browser-demo` | Vite + TypeScript + Canvas 几何与属性验证页面 |

两个包通过 pnpm workspace 或本地 tgz 安装包使用。TypeScript 提供宿主接口，Rust/WASM 负责协议解码与结构校验。

## 2. 构建和启动

需要 Rust 1.92+、Node.js 22.12+、pnpm。首次准备：

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

打开开发服务器输出的地址后，访问 `/examples/browser-demo/`。默认开发端口 5198，可通过 `TOPOBUF_BROWSER_PORT` 修改。测试脚本自动选择空闲回环端口，使用独立的测试服务。

构建脚本要求 wasm-bindgen CLI 与 Rust crate 的固定版本一致；可以使用 `WASM_BINDGEN` 指定已安装的匹配工具；构建使用 Cargo 与 wasm-bindgen CLI。

```sh
pnpm build:demo
pnpm typecheck:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

`pnpm test:browser` 使用已构建的 TS/WASM、参考样例和生产 Demo 文件；完整复现应先运行 `pnpm build:browser && pnpm build:demo`。生产入口在 `examples/browser-demo/dist/examples/browser-demo/index.html`，部署时保留同一 dist 下 assets 的目录关系。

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

默认后端在当前线程调用 WASM。大块数据可选择 Worker。`readChunk` 接受目录位置 `entry.position`；`entry.id` 用于标识 wire Chunk。

`queryBBox` 在源 CRS 中对具有 BBox 的 Chunk 通过按需构建的 16 叉索引筛选相交块，返回候选块的目录项。纯 NULL/EMPTY 等省略 BBox 的块通过目录位置读取。精确要素筛选可在消费层基于候选块继续处理。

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
const dataset = await TopoBufDataset.open(file); // File extends Blob，直接按本地文件分段读取
const fromBlob = await TopoBufDataset.open(blob);
const fromBuffer = await TopoBufDataset.open(arrayBuffer);
const fromView = await TopoBufDataset.open(uint8Array);
```

ArrayBuffer/Uint8Array 输入在打开时复制为独立数据，支持带 byteOffset 的子视图。默认内存文件上限 64 MiB；较大文件优先通过 Blob/File 按块 slice，输入缓冲区由普通 ArrayBuffer 提供。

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

Point/MultiPoint 的 `geometry.coordinates` 为绝对 Float64，`offsets` 索引点数。线/面通过 `arcRefs` 引用共享 `chunk.arcs`；消费层按环和部件 offsets 拼接 Arc 后进行几何处理。

| 几何 | `geometry` 中使用的层次 |
|---|---|
| Point / MultiPoint | offsets → coordinates 的点 |
| LineString | offsets → arcRefs |
| MultiLineString | offsets → partOffsets → arcRefs |
| Polygon | offsets → ringOffsets → arcRefs |
| MultiPolygon | offsets → polygonOffsets → ringOffsets → arcRefs |

Arc 方向：`id = ref >>> 1`，`reverse = (ref & 1) !== 0`。反转按整个坐标元组；拼接时只省略分段产生的一个重复端点，原始重复顶点保留。`visitArc` 提供直接遍历原始坐标缓冲区的辅助函数。

| 字段类型 | JS values |
|---|---|
| BOOL | Uint8Array，0/1 |
| INT32 / UINT32 | Int32Array / Uint32Array |
| INT64 / UINT64 | BigInt64Array / BigUint64Array |
| FLOAT32 / FLOAT64 | Float32Array / Float64Array |
| STRING | Uint32Array，索引 `chunk.strings` |
| TIMESTAMP_MILLIS | BigInt64Array，Unix 毫秒 |

缺失属性由 presence=0 表达，NULL 为 presence=1/validity=0；`propertyAt` 分别返回 undefined/null。几何 validity=0 是 NULL；validity=1、最外层空区间是 EMPTY。空 bitmap 表示全有效。

Metadata 中的全局 featureCount、目录 offset/length、LayerView.rowStart 都是 bigint；转换为 Number 前应执行安全整数范围检查。`JSON.stringify` BigInt 需要调用方提供 replacer。

## 6. 无损与 Buffer 所有权

权威坐标仍以原始 `u64` 位模式保存在协议中。WASM 输出先复制为 JS 拥有的 BigUint64Array buffer，再以 Float64Array 解释该 buffer。这一过程保持原始 64 位位模式，以逐位一致作为坐标恢复的验收规则。

返回的 TypedArray **由 JS 独立拥有内存**。WASM 后续分配、memory.grow、释放 decoder、关闭 dataset 或终止 Worker 后，已交付的数组保持有效。Worker 通过 Transferable 转移这些独立 ArrayBuffer；需要额外线程转移时可使用 `transferableBuffers(chunk)` 获取去重清单。

内存路径由输入复制、WASM 解压与 Protobuf 分配、JS 独立输出三个阶段组成。列式接口直接交付 offsets、引用和值缓冲区，物化 Feature/Geometry/属性对象由消费层按需进行。readonly 标注约束结构赋值，TypedArray 元素由拥有该结果的调用方管理和修改。

浏览器中的绘图、投影和 GPU 上传属于消费层。展示坐标使用独立缓冲区，原始 Float64 缓冲区作为权威数据保留。

## 7. HTTP Range 部署

浏览器先请求最后 24 字节（`Range: bytes=-24`），从文件尾取出目录的位置和长度。服务器返回 206 时，SDK 再读取 16 字节文件头、带元数据的文件前缀和完整目录。此时还没有下载几何数据。

在地图中调用 `dataset.readChunks({ bbox, signal })`。SDK 首次查询时会按连续 16 个块合并包围盒，逐层构建内存索引。读取器按文件顺序请求命中的压缩块。每个块都能独立解码。应用收到一个块就可以绘制其中的要素，无需等其他块下载完成。

平移地图时保留同一个 dataset，用 AbortController 取消上一次视口的读取。命中缓存时不再下载该块。示例页面默认遍历全部块并绘制所选图层，按视口下载需要传入源坐标系下的 bbox。

服务应提供：

```http
Accept-Ranges: bytes
ETag: "immutable-content-version"
Access-Control-Expose-Headers: ETag, Content-Range, Content-Length, Accept-Ranges, Content-Encoding
```

跨域自定义鉴权、If-Range 等请求的 CORS 预检也需要服务配置允许。鉴权信息与文件内容应按应用的私有缓存策略管理；接口通过 `source.headers` 和 `source.credentials` 配置请求上下文。

默认 Range 模式以强 ETag 标识一个稳定的文件版本。后续请求带 If-Range，响应必须为206，且 ETag、总长度、Content-Range 必须一致；检测到版本变化时返回一致性错误，应用重新打开数据集获取新的完整目录。

初次响应200时允许有界全量回退，默认 `maxFullDownloadBytes = 64 MiB`，读取过程中继续检查实际字节数。进入 Range 模式后，后续响应要求为 206 且范围一致；HTTP416、截断、长度差异或整文件 Content-Encoding 返回明确错误。

仅对外部保证不可变的内容地址，才显式设置 `source.allowUnvalidatedRanges = true`。该模式的版本一致性由外部内容寻址或不可变存储契约提供；常规 URL 使用默认强 ETag 校验。

## 8. Worker、取消与限制

一个 TopoBufWorkerPool 同时服务一个打开的数据集；关闭该数据集后，可复用未 close 的 pool 打开另一个数据集。每个 Worker 拥有独立 WASM 实例，默认 2 个、最多 8 个，实例数量由配置与资源预算确定。

队列和输入字节数都受限。队列满返回 QUEUE_FULL，预算超限返回 BUDGET，调用方按背压结果调整提交节奏。默认单 pool 输入字节总预算64 MiB；目录另有固定上限，输出由调用方管理。

取消等待中的任务只移除该任务；取消已经进入同步 WASM 的任务会终止对应 Worker 并重建实例。运行超时也重建 Worker；初始化失败、消息损坏和关闭会拒绝待完成 Promise。调用方保留原始输入 frame，工作线程接收独立副本。

主线程同步 WASM 在执行前检查 AbortSignal；需要在计算期间中断任务时使用 Worker 后端，由实例终止与重建完成取消。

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

这些配置分别约束各层资源。页面实际 RSS 还包括多个 Worker、JS 输出、网络缓冲和压缩器工作区；消费完 ChunkView 后应释放对应引用。Zstd 浏览器端使用 pure-Rust ruzstd，提前检查 frame window，解压完整的独立压缩流。四种解码 NONE/Gzip/Brotli/Zstd 都有真实浏览器用例。

## 9. 打包和自定义部署

Vite 示例验证了 ESM、module Worker 和 WASM 资源的生产打包。其他构建器需把同版本的生成 glue 和 `.wasm` 一起部署，并支持 module Worker。CSP 根据应用部署允许相关脚本、Worker 和 WebAssembly；线程通信使用普通 ArrayBuffer Transferable，运行环境按这种内存模型配置 CSP 与 Worker 权限。

```ts
import { initTopoBuf } from '@topobuf/js';
await initTopoBuf({ module_or_path: '/static/topobuf_wasm_bg.wasm' });
```

上例配置当前线程初始化；自定义 Worker 部署可以提供 `workerFactory`，在自定义 Worker entry 初始化同版本 WASM 后使用解码接口。默认 Worker entry 按包相对地址加载生成资产。

## 10. 验证与实测

`tests/browser` 的 Playwright 用例在 Chromium、Firefox、WebKit 执行：Rust 生成六类几何，DataView/BigUint64 逐位比较，覆盖正负零、1 ULP、次正规数、重复顶点、反向 Arc、NULL/EMPTY、BigInt 属性与时间戳、四种压缩、Range/ETag、取消重建、缓存隔离和生产构建。

浏览器能力回归见 [BROWSER-VERIFICATION.md](BROWSER-VERIFICATION.md)，独立协议套件见 [交付验证](BROWSER-CONTRACT-VERIFICATION.md)。[真实数据基准](BENCHMARKS.md) 记录 building 与 LUCC 在内存字节、原生格式视图和完整几何属性物化之间的计时，按对应数据集、环境与终点解释。

参考：
- wasm-bindgen TypedArray view 与生命周期：https://wasm-bindgen.github.io/wasm-bindgen/examples/webgl.html
- WebAssembly.Memory.grow：https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/grow
- HTTP Range：https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Range_requests
- ruzstd 0.8.1：https://docs.rs/ruzstd/0.8.1/ruzstd/
