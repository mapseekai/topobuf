# @topobuf/js

## 中文

在浏览器中通过 WebAssembly 按块读取 TopoBuf 文件。将本地 `.tgz` 包安装到支持 ES module 与 `.wasm` 资源的应用中即可使用。

```ts
import { TopoBufDataset } from '@topobuf/js';

const ds = await TopoBufDataset.open('/data/parcels.topobuf');
try {
	for await (const chunk of ds.readChunks({ bbox: [116, 39, 117, 40] })) {
		console.log(chunk.layers);
	}
} finally {
	ds.close();
}
```

服务端需要支持 HTTP 字节范围请求并返回强 `ETag`。包围盒按源坐标系匹配整块，需要精确裁剪时请在应用内再筛选要素。

## English

Read TopoBuf files in the browser using WebAssembly. Install the local tarball into a project that supports ES modules and `.wasm` assets.

Serve files with a strong `ETag` and HTTP byte ranges. A bounding box matches whole chunks, so some returned features may fall outside the viewport.

Apache-2.0. See `LICENSE`.
