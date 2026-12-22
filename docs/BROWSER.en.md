# Read a viewport in the browser

[中文浏览器接口](BROWSER.md) · [English quick start](../README.md)

## Build the sample

Use Node.js 24, pnpm 11.15.1 and Rust 1.92. Run these commands in the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

Open `/examples/browser-demo/` on the development server. Select **加载样例** to load the sample. Choose a layer. The demo reads all chunks in sequence and draws the selected layer. To restrict downloads to a viewport, pass a bounding box as shown below.

## Request the visible chunks

Use coordinates in the dataset's coordinate reference system. The box contains the minimum X, minimum Y, maximum X and maximum Y. For EPSG:4326 use longitude first.

```ts
import { TopoBufDataset } from '@topobuf/js';

const ds = await TopoBufDataset.open('/data/parcels.topobuf');
try {
	for await (const chunk of ds.readChunks({ bbox: [116, 39, 117, 40] })) {
		console.log(chunk.layers.map(layer => layer.name));
	}
} finally {
	ds.close();
}
```

Replace the log with your draw call. Render each chunk as it arrives. Apply a feature filter if you need precise intersections. A matching chunk can contain features outside the box.

For repeated pans, keep the dataset open until you remove the map layer. Pass an `AbortSignal` to `readChunks` to cancel an obsolete view. The SDK caches compressed frames. A cache hit avoids another download. Use `TopoBufWorkerPool` from `@topobuf/worker` as the `backend` to move decoding off the main thread. Close the dataset before you close the pool.

## Check your HTTP server

1. Open the network panel in your browser. Load the file by URL.
2. Check the first request for `Range: bytes=-24`. The footer gives the position and length of the index. The SDK reads the header, metadata and full index before it requests any geometry.
3. Check for `206 Partial Content`, a matching `Content-Range` and a strong `ETag`. Each later request uses `If-Range`. If the version changes, reopen the dataset.
4. Disable whole-file HTTP compression for `.topobuf` files. The index refers to byte positions in the original file. Each chunk already supports its own compression.
5. For cross-origin requests, allow the application origin, `Range` and `If-Range`. Expose `Content-Range`, `ETag` and `Content-Encoding` to JavaScript.

If the first response returns status 200, the SDK downloads the whole file up to a default limit of 64 MiB. That path saves no bandwidth. Check the server or CDN configuration if you expected range requests.

The first spatial query builds a 16-way tree over chunk bounds in memory. Spatial sorting at write time can reduce the number of matching chunks. A view that intersects every chunk still reads the whole dataset.
