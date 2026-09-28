# @topobuf/worker

TopoBuf Worker 后端：有界队列和字节预算、module Worker、WASM 同步任务取消时重建实例、Transferable 列式输出。

```ts
import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';
const pool = new TopoBufWorkerPool({ size: 2 });
try {
  const ds = await TopoBufDataset.open('/data/parcels.topobuf', { backend: pool });
  try { const chunk = await ds.readChunk(0); consume(chunk); }
  finally { ds.close(); }
} finally { pool.close(); }
```

一个 pool 同时绑定一个 dataset；各 Worker 独立拥有自己的 WASM 实例与拓扑数据。详细生命周期、取消和部署要求见 [浏览器接入文档](../../docs/BROWSER.md)。
