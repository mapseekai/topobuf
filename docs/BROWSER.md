# TopoBuf 浏览器运行时

本文对应 TopoBuf 0.3.0-alpha.1，读取 wire 0.2。浏览器端是一个基于 TypeScript 和 Rust/WASM 的**列式解码器**，向应用交付原始精度坐标、共享 Arc 和属性列。

## 1. 组成

| 模块 | 职责 |
|---|---|
| `crates/topobuf-wasm` | 接收限长目录与 Chunk frame，解压、校验并输出独立的 TypedArray |
| `crates/topobuf/src/columnar.rs` | 直接校验列式结构、offset、Arc 拼接、环闭合、属性和预算 |
| `crates/topobuf/src/transport.rs` | 与宿主无关的 Header、Footer、Catalog 与 Chunk framing/CRC 校验 |
| `packages/topobuf-js`（`@topobuf/js`） | URL、Blob、File、ArrayBuffer 读取，HTTP Range，目录，16 叉内存索引（`src/spatial.ts`），压缩帧 LRU 和并发限制 |
| `packages/topobuf-worker`（`@topobuf/worker`） | 有界 Worker 队列、独立 WASM 实例、取消或超时重建和 Transferable 输出 |
| `examples/browser-demo` | 基于 Vite、TypeScript 和 Canvas 的几何与属性演示页 |

两个包通过 pnpm workspace 或本地 tgz 安装包使用。TypeScript 封装宿主交互，Rust/WASM 负责协议解码和结构校验。

## 2. 构建和启动

前置依赖为 Rust 1.92+、Node.js 24 和 pnpm 11.15.1。首次准备执行：

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

启动开发服务器后访问 `/examples/browser-demo/`。默认端口是 5198，可通过环境变量 `TOPOBUF_BROWSER_PORT` 修改。测试脚本会自行挑选空闲回环端口并拉起独立服务。

构建脚本要求 `wasm-bindgen` CLI 与 Rust crate 版本严格匹配。如果已在别处装好匹配版本，可用 `WASM_BINDGEN` 环境变量指定路径。

```sh
pnpm build:demo
pnpm typecheck:demo
pnpm exec playwright install chromium firefox webkit
pnpm test:browser
```

`pnpm test:browser` 依赖已经构建好的 TS/WASM、参考样例和生产 Demo 产物。完整复现前先执行 `pnpm build:browser && pnpm build:demo`。生产构建入口位于 `examples/browser-demo/dist/examples/browser-demo/index.html`，部署时需保留同一 `dist` 目录下的 `assets` 相对路径。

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

默认后端在当前线程直接调用 WASM。遇到大块数据时可以改用 Worker 池。`readChunk` 的参数是目录位置 `entry.position`，`entry.id` 则是 wire 层的 Chunk 标识。

`queryBBox` 在源 CRS 中对带有 BBox 的 Chunk 通过按需构建的 16 叉内存索引筛选相交块，返回候选块的目录项。纯 NULL 或纯 EMPTY 等省略 BBox 的块需按目录位置读取。更细粒度的要素筛选由调用方在候选块内自行完成。

顺序遍历全部或候选块：

```ts
for await (const chunk of dataset.readChunks({
  bbox: [116, 39, 117, 40],
  signal: controller.signal,
})) {
  consumeChunk(chunk);
}
```

这个异步生成器每次只请求一个块。需要有限并发时，可同时发起多个 `readChunk` 调用，Dataset 和 Worker 层会继续执行各自的并发与队列限制。

## 4. 本地输入

```ts
const dataset = await TopoBufDataset.open(file); // File 继承 Blob，按需分段读取
const fromBlob = await TopoBufDataset.open(blob);
const fromBuffer = await TopoBufDataset.open(arrayBuffer);
const fromView = await TopoBufDataset.open(uint8Array);
```

打开 `ArrayBuffer` 或 `Uint8Array` 时会复制出一份独立数据，支持带 `byteOffset` 的子视图。内存文件默认上限为 64 MiB。更大的本地文件请直接传 `File` 或 `Blob`，让 SDK 按块 `slice` 读取。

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

几何类型编号与 wire 一致，分别为 1 Point、2 MultiPoint、3 LineString、4 MultiLineString、5 Polygon、6 MultiPolygon。

Point 与 MultiPoint 的 `geometry.coordinates` 存放绝对 Float64 坐标，`offsets` 索引点数。线和面通过 `arcRefs` 引用共享的 `chunk.arcs`，调用方按环与部件的 offsets 拼接 Arc 即可还原几何。

| 几何 | `geometry` 中使用的层级 |
|---|---|
| Point、MultiPoint | `offsets` 索引 `coordinates` 中的点 |
| LineString | `offsets` 索引 `arcRefs` |
| MultiLineString | `offsets` 经 `partOffsets` 索引 `arcRefs` |
| Polygon | `offsets` 经 `ringOffsets` 索引 `arcRefs` |
| MultiPolygon | `offsets` 经 `polygonOffsets`、`ringOffsets` 索引 `arcRefs` |

Arc 引用按 `id = ref >>> 1`、`reverse = (ref & 1) !== 0` 解包。反转按完整坐标元组进行，拼接时只去掉分段产生的一个重复端点，保留原始重复顶点。`visitArc` 辅助函数可以直接遍历原始坐标缓冲。

| 字段类型 | JS values |
|---|---|
| `BOOL` | `Uint8Array`，取值 0 或 1 |
| `INT32` / `UINT32` | `Int32Array` / `Uint32Array` |
| `INT64` / `UINT64` | `BigInt64Array` / `BigUint64Array` |
| `FLOAT32` / `FLOAT64` | `Float32Array` / `Float64Array` |
| `STRING` | `Uint32Array`，索引 `chunk.strings` |
| `TIMESTAMP_MILLIS` | `BigInt64Array`，Unix 毫秒 |

属性键缺失对应 `presence=0`，显式 NULL 对应 `presence=1` 且 `validity=0`。`propertyAt` 会分别返回 `undefined` 和 `null`。几何的 `validity=0` 表示 NULL，`validity=1` 且最外层区间为空表示 EMPTY。空位图代表全部有效。

Metadata 中的全局 `featureCount`、目录 `offset`/`length` 以及 `LayerView.rowStart` 都是 `bigint`。转为 `Number` 前应检查是否落在安全整数范围内。使用 `JSON.stringify` 序列化 `BigInt` 时需自备 replacer。

## 6. 无损与 Buffer 所有权

协议里坐标以原始 `u64` 位模式存储。WASM 输出先复制进 JS 拥有的 `BigUint64Array` 缓冲，再按 `Float64Array` 视图解释同一个底层缓冲，确保 64 位位模式逐位一致。

返回的 TypedArray **由 JS 独立拥有**。后续 WASM 分配、`memory.grow`、释放 decoder、关闭 dataset 乃至终止 Worker，都不会使已经拿到的数组失效。Worker 用 Transferable 直接转移这些 `ArrayBuffer`。若应用还要把它们转交给其他线程，可用 `transferableBuffers(chunk)` 拿到去重后的清单。

内存使用分为输入复制、WASM 解压与 Protobuf 分配、以及 JS 独立输出三个阶段。列式接口直接交付 offsets、引用和值缓冲，需要 `Feature` 对象时再由调用方自行构建。TypeScript 的 `readonly` 标注只约束属性赋值，底层 TypedArray 元素可由调用方自由修改。

绘图、投影和 GPU 上传属于渲染层工作。建议为显示坐标另开缓冲区，原始 Float64 缓冲作为权威数据保留。

## 7. HTTP Range 部署

打开 URL 时，浏览器会先请求文件最后 24 字节（`Range: bytes=-24`），从 Footer 拿到目录的位置和长度。服务端返回 206 后，SDK 再读取 16 字节文件头、包含元数据的前缀和完整目录，此时还没拉取任何几何数据。

在地图应用中调用 `dataset.readChunks({ bbox, signal })` 时，SDK 会在首次查询按每 16 个连续块合并包围盒，逐层构建内存索引。读取器按文件顺序拉取命中的压缩块，每块都能独立解码，收到一块就可以马上渲染，不必等其余块下完。

平移地图时保持同一个 `dataset` 实例，用 `AbortController` 取消上一次视口的请求。命中缓存的块不会重复下载。演示页面默认遍历全部块并绘制当前图层，要按视口下载需自行传入源坐标系下的 `bbox`。

服务端需要返回以下响应头：

```http
Accept-Ranges: bytes
ETag: "immutable-content-version"
Access-Control-Expose-Headers: ETag, Content-Range, Content-Length, Accept-Ranges, Content-Encoding
```

跨域场景若携带自定义鉴权头或 `If-Range`，还需正确配置 CORS 预检。鉴权参数和私有缓存策略由应用控制，SDK 通过 `source.headers` 和 `source.credentials` 透传请求配置。

默认 Range 模式用强 ETag 锁定文件版本。后续请求会携带 `If-Range`，服务端必须返回 206，且 ETag、总长度和 `Content-Range` 要与初次请求一致。若发现文件版本变化，SDK 会报一致性错误，应用需要重新打开数据集拉取新目录。

如果初次请求返回 200，SDK 允许在默认 `maxFullDownloadBytes = 64 MiB` 上限内做全量回退，并在读取时持续检查实际字节数。一旦进入 Range 模式，后续响应必须返回 206 且范围一致。HTTP 416、数据截断、长度不符或整文件 `Content-Encoding` 都会直接报错。

只有当 URL 本身保证不可变（例如内容寻址存储）时，才应显式开启 `source.allowUnvalidatedRanges = true`。常规 URL 请保持默认的强 ETag 校验。

## 8. Worker、取消与限制

一个 `TopoBufWorkerPool` 同一时间只能服务一个打开的数据集。关闭该数据集后，如果 pool 本身没关闭，可以继续给下一个数据集复用。每个 Worker 各自持有独立的 WASM 实例，默认 2 个，上限 8 个。

任务队列和输入字节数都设有上限。队列满时报 `QUEUE_FULL`，字节超限时报 `BUDGET`，调用方应据此做背压控制。单个 pool 的默认输入字节总预算为 64 MiB，目录另有固定上限，输出缓冲的生命周期由调用方负责。

取消尚在排队中的任务只会将其移出队列。如果任务已经进入同步 WASM 执行，取消会直接终止该 Worker 并重建新实例。执行超时同样会触发重建。初始化失败、消息损坏或调用关闭时，所有待完成的 Promise 都会被拒绝。调用方仍保留原输入 frame，Worker 拿到的是独立副本。

主线程同步 WASM 仅在执行前检查 `AbortSignal`。如果需要在解码中途强制打断，请使用 Worker 后端。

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

这些数值各自约束对应层级的资源，页面总 RSS 还会叠加多个 Worker、JS 输出、网络缓冲和压缩工作区，用完 `ChunkView` 后应及时释放引用。浏览器端 Zstd 解压使用纯 Rust 实现 `ruzstd`，会预先检查 frame window 并解压完整独立流。五种模式（NONE、Gzip、Brotli、Zstd、ShuffleZstd）都有真实浏览器测试覆盖。

## 9. 打包和自定义部署

Vite 示例已经验证了 ESM、module Worker 和 WASM 的生产打包。使用其他构建工具时，请确保把同版本的 glue JS 和 `.wasm` 文件一并部署，并开启 module Worker 支持。CSP 需放行相关脚本、Worker 和 WebAssembly，线程间仅通过普通 `ArrayBuffer` Transferable 通信。

```ts
import { initTopoBuf } from '@topobuf/js';
await initTopoBuf({ module_or_path: '/static/topobuf_wasm_bg.wasm' });
```

上面的示例用于初始化主线程 WASM。若需自定义 Worker 部署，可传入 `workerFactory`，在自己的 Worker 入口里初始化同版本 WASM 后调用解码接口。默认 Worker 入口会按包内相对路径加载生成资产。

## 10. 验证与实测

`tests/browser` 的 Playwright 用例运行在 Chromium、Firefox 和 WebKit 上。测试使用 Rust 生成的六类几何，用 `DataView` 和 `BigUint64` 逐位比对坐标，覆盖正负零、1 ULP、次正规数、重复顶点、反向 Arc、NULL/EMPTY、BigInt 属性与时间戳、五种压缩（含 `shuffle-zstd`）、Range/ETag、取消重建、缓存隔离和生产构建加载。`tests/browser/spatial.spec.ts` 另外验证 16 叉内存索引 `PackedTree` 与线性扫描结果和顺序一致。

回归测试汇总见 [BROWSER-VERIFICATION.md](BROWSER-VERIFICATION.md)，独立 HTTP 协议套件见 [浏览器交付与独立协议验证](BROWSER-CONTRACT-VERIFICATION.md)。building 和 LUCC 的真实数据体积、原生视图和完整对象展开耗时见 [基准总览](BENCHMARKS.md)。

参考资料：

- [wasm-bindgen TypedArray 视图与生命周期](https://wasm-bindgen.github.io/wasm-bindgen/examples/webgl.html)
- [WebAssembly.Memory.grow](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/grow)
- [HTTP Range](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Range_requests)
- [ruzstd 0.8.1](https://docs.rs/ruzstd/0.8.1/ruzstd/)
