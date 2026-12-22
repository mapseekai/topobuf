# @topobuf/worker

## 中文

`@topobuf/js` 的 module Worker 解码后端。它限制任务队列与输入字节数，通过 Transferable 交付列式输出，并在取消同步 WASM 任务时自动重建 Worker 实例。

```ts
import { TopoBufDataset } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';

const pool = new TopoBufWorkerPool({ size: 2 });
try {
	const ds = await TopoBufDataset.open('/data/parcels.topobuf', { backend: pool });
	try {
		if (ds.entries().length) console.log(await ds.readChunk(0));
	} finally {
		ds.close();
	}
} finally {
	pool.close();
}
```

一个 pool 同一时间只绑定一个打开的 dataset，每个 Worker 持有独立的 WASM 实例与解码数据。请先关闭 dataset，再关闭 pool。

## English

Module Worker backend for `@topobuf/js`. Install matching local tarballs for `@topobuf/js` and `@topobuf/worker`. Bind one pool to one open dataset at a time, and close the dataset before closing the pool. Each worker owns an isolated WASM instance.

Apache-2.0. See `LICENSE`.
