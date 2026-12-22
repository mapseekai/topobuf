# @topobuf/worker

TopoBuf Worker 后端：有界队列和字节预算、module Worker、WASM 同步任务取消时重建实例、Transferable 列式输出。

```ts
import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';
const pool = new TopoBufWorkerPool({ size: 2 });
try {
  const ds = await TopoBufDataset.open('/data/parcels.topobuf', { backend: pool });
  try { if (ds.entries().length) console.log(await ds.readChunk(0)); }
  finally { ds.close(); }
} finally { pool.close(); }
```

一个 pool 同时绑定一个 dataset；各 Worker 独立拥有自己的 WASM 实例与拓扑数据。关闭数据集后再关闭 pool。

Install the matching local tarballs for `@topobuf/js` and `@topobuf/worker`. Use one pool per open dataset. Close the dataset before closing the pool. Each worker owns its WASM instance.

Apache-2.0. See `LICENSE`.
