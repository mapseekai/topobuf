# @topobuf/js

Read a TopoBuf file with WebAssembly. Install the local tarball in a browser project that supports ES modules and WASM assets.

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

Use a strong ETag and HTTP byte ranges. A bounding box selects whole chunks. A feature can fall outside the view.

浏览器按块读取文件。服务器需要支持字节范围请求并返回强 ETag。包围盒使用源坐标系，查询返回整个候选块。需要精确结果时，请在应用中筛选要素。

Apache-2.0. See `LICENSE`.
