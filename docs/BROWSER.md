# TopoBuf 浏览器运行时

本文对应 TopoBuf 0.3.0-alpha.1（wire 0.2）。浏览器端是基于 TypeScript 和 Rust/WASM 的列式解码器，交付原始精度坐标、共享 Arc 和属性列。

## 1. 组成

| 模块 | 职责 |
|---|---|
| `crates/topobuf-wasm` | 解压、校验目录与 Chunk frame，输出独立的 TypedArray |
| `crates/topobuf/src/columnar.rs` | 校验列式结构、offset、Arc 拼接、环闭合、属性和预算 |
| `crates/topobuf/src/transport.rs` | 宿主无关的 Header、Footer、Catalog 与 Chunk framing/CRC 校验 |
| `packages/topobuf-js`（`@topobuf/js`） | 输入源、HTTP Range、目录、16 叉内存索引（`src/spatial.ts`）、压缩帧 LRU 与并发限制 |
| `packages/topobuf-worker`（`@topobuf/worker`） | 有界 Worker 队列、独立 WASM 实例、取消或超时重建和 Transferable 输出 |
| `examples/browser-demo` | Vite + TypeScript + Canvas 演示页 |

## 2. 构建与启动

需要 Rust 1.92+、Node.js 24 和 pnpm 11.15.1。首次准备：

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

打开开发服务器地址下的 `/examples/browser-demo/`（默认端口 5198，可用 `TOPOBUF_BROWSER_PORT` 修改）。构建脚本要求 `wasm-bindgen` 版本与 crate 一致，也可通过 `WASM_BINDGEN` 指定路径。生产打包入口为 `examples/browser-demo/dist/examples/browser-demo/index.html`。

## 3. 基本用法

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
  for (const entry of dataset.queryBBox([116, 39, 117, 40])) {
    const chunk = await dataset.readChunk(entry.position);
    for (const layer of chunk.layers) {
      const col = layer.columns.find(c => c.name === 'name');
      if (col && layer.featureCount > 0) console.log(propertyAt(col, 0, chunk.strings));
    }
  }
} finally {
  dataset.close();
  pool.close();
}
```

默认后端在主线程调用 WASM，大块数据可改用 Worker 池。`readChunk` 接受目录位置 `entry.position`（`entry.id` 是 wire Chunk ID）。`queryBBox` 通过按需构建的 16 叉内存索引筛选相交块，省略 BBox 的空块需按目录位置读取。

顺序遍历候选块可用异步生成器（如需并发，直接并行调用 `readChunk`）：

```ts
for await (const chunk of dataset.readChunks({
  bbox: [116, 39, 117, 40],
  signal: controller.signal,
})) {
  consumeChunk(chunk);
}
```

本地输入支持 `File`、`Blob`、`ArrayBuffer` 和 `Uint8Array`。内存缓冲默认上限 64 MiB，大文件建议直接传 `File` 或 `Blob` 按块 `slice` 读取。

## 4. ChunkView 与 TypedArray

```text
ChunkView
  id, dimensions, bbox, strings: string[]
  arcs: { offsets: Uint32Array, coordinates: Float64Array }
  layers[]: {
    id, name, geometryType, featureCount, rowStart: bigint,
    validity: Uint8Array, ids: { type, validity, values },
    geometry: { offsets, partOffsets, polygonOffsets, ringOffsets, arcRefs, coordinates },
    columns[]: { name, type, presence, validity, values }
  }
```

几何类型编号为 1 Point、2 MultiPoint、3 LineString、4 MultiLineString、5 Polygon、6 MultiPolygon。Point/MultiPoint 直接读 `geometry.coordinates`，线面经 `arcRefs` 引用 `chunk.arcs`（`id = ref >>> 1`，`reverse = (ref & 1) !== 0`），可用 `visitArc` 直接遍历。

| 字段类型 | JS 类型 |
|---|---|
| `BOOL` | `Uint8Array`（0 或 1） |
| `INT32` / `UINT32` | `Int32Array` / `Uint32Array` |
| `INT64` / `UINT64` | `BigInt64Array` / `BigUint64Array` |
| `FLOAT32` / `FLOAT64` | `Float32Array` / `Float64Array` |
| `STRING` | `Uint32Array`（索引 `chunk.strings`） |
| `TIMESTAMP_MILLIS` | `BigInt64Array`（Unix 毫秒） |

属性缺失为 `presence=0`（`propertyAt` 返回 `undefined`），显式 NULL 为 `presence=1` 且 `validity=0`（返回 `null`）。几何 `validity=0` 为 NULL，`validity=1` 且最外层区间为空为 EMPTY，空位图代表全部有效。全局 `featureCount`、目录 `offset`/`length` 与 `rowStart` 均为 `bigint`。

## 5. Buffer 所有权

坐标从 WASM 复制进 JS 拥有的 `BigUint64Array`，再按 `Float64Array` 视图解释，确保 64 位位模式逐位一致。返回的 TypedArray **由 JS 独立拥有**，后续 `memory.grow`、释放 decoder、关闭 dataset 或终止 Worker 都不会让结果失效。向其他线程转移缓冲时可用 `transferableBuffers(chunk)`。

## 6. HTTP Range 部署

打开 URL 时先请求最后 24 字节（`Range: bytes=-24`），收到 206 后再读 16 字节文件头、元数据前缀和完整目录。之后调用 `readChunks({ bbox, signal })` 会按文件顺序拉取命中块，收到一块即可渲染。平移地图时请复用 `dataset`，用 `AbortController` 取消过期请求。

服务端需返回：

```http
Accept-Ranges: bytes
ETag: "immutable-content-version"
Access-Control-Expose-Headers: ETag, Content-Range, Content-Length, Accept-Ranges, Content-Encoding
```

默认模式使用强 ETag 与 `If-Range` 锁定版本，发现版本变化会报错并要求重新打开。初次响应 200 时允许在 `maxFullDownloadBytes`（默认 64 MiB）内回退全量下载。HTTP 416、截断、长度不符或整文件 `Content-Encoding` 都会直接报错。仅对内容寻址等绝对不可变的 URL 才设置 `source.allowUnvalidatedRanges = true`。

## 7. Worker、取消与默认限制

一个 `TopoBufWorkerPool` 同时只服务一个打开的 dataset，关闭 dataset 后可复用。每个 Worker 独立持有 WASM 实例（默认 2 个，上限 8 个）。队列满报 `QUEUE_FULL`，输入字节超限报 `BUDGET`。排队任务取消直接移出，执行中任务取消或超时会终止并重建该 Worker 实例。主线程同步 WASM 仅在执行前检查 `AbortSignal`。

| 默认配置 | 数值 |
|---|---:|
| 单个解压 Protobuf | 32 MiB |
| WASM 列式内存估算 / 链接内存上限 | 256 MiB / 512 MiB |
| Dataset 并发读取 / 等待队列 | 2 / 16 |
| 压缩帧 LRU | 16 MiB |
| Worker 数量 / 等待任务 / 输入预算 | 2 / 16 / 64 MiB |
| HTTP / Worker 单次超时 | 30 秒 |

浏览器端 Zstd 使用纯 Rust `ruzstd 0.8.1`，支持 NONE、Gzip、Brotli、Zstd 和 ShuffleZstd 五种模式。

## 8. 自定义部署与测试

使用其他构建工具时，需将同版本 glue JS 和 `.wasm` 一并部署并启用 module Worker。主线程自定义 WASM 路径可用 `initTopoBuf({ module_or_path })`，自定义 Worker 可传入 `workerFactory`。

测试命令与覆盖范围见 [测试与复现](TESTING.md)，实测体积与读取速度见 [基准报告总览](benchmarks/README.md)。
