# @topobuf/js

Read a TopoBuf file in the browser using WebAssembly. Install the local tarball into a project that supports ES modules and `.wasm` assets.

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

Serve files with a strong ETag and HTTP byte ranges. A bounding box matches whole chunks, so some returned features may fall outside the viewport.

浏览器端按块读取文件，服务端需要支持字节范围请求并返回强 ETag。包围盒按源坐标系匹配整块，需要精确裁剪时请在应用内再筛一遍要素。

Apache-2.0. See `LICENSE`.
