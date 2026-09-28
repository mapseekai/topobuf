# @topobuf/js

TopoBuf wire 0.2 浏览器读取与列式解码接口。使用 Rust/WASM；返回独立 Float64Array、BigInt64Array、Uint32Array 等，以列式缓冲区直接交付数据。

```ts
import { TopoBufDataset } from '@topobuf/js';
const ds = await TopoBufDataset.open(file); // File / Blob / Uint8Array / ArrayBuffer / URL
try {
  for await (const chunk of ds.readChunks()) consume(chunk);
} finally { ds.close(); }
```

通过仓库 workspace 或本地 tgz 包集成。首次运行 `pnpm build:browser` 生成匹配的 WASM glue 和 JS。完整 API、Range 服务器要求、预算和 Worker 示例见 [浏览器接入文档](../../docs/BROWSER.md)。
