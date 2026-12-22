# Read a viewport in the browser

[中文浏览器接口](BROWSER.md) · [English quick start](../README.md)

## Build the sample

Install Node.js 24, pnpm 11.15.1, and Rust 1.92, then run these commands from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

Open `/examples/browser-demo/` on the development server, click **加载样例** to load the built-in file, and pick a layer. The demo reads every chunk sequentially and draws the selected layer. To download only a viewport, pass a bounding box as shown below.

## Request the visible chunks

Specify coordinates in the dataset's coordinate reference system as `[minX, minY, maxX, maxY]`, putting longitude first for EPSG:4326.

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

Replace the `console.log` call with your drawing code so each chunk renders as it arrives. Because a matching chunk can still hold features outside the box, add a feature filter if you need exact intersections.

For repeated pans, keep the dataset open until you remove the map layer and pass an `AbortSignal` to `readChunks` to cancel stale views. Cached compressed frames avoid duplicate downloads. To move decoding off the main thread, pass a `TopoBufWorkerPool` from `@topobuf/worker` as `backend`, and close the dataset before closing the pool.

## Check your HTTP server

1. Open the browser network panel and load the file by URL.
2. Confirm the first request sends `Range: bytes=-24`. The footer points to the index, so the SDK fetches the header, metadata, and full index before requesting any geometry.
3. Confirm the response is `206 Partial Content` with a matching `Content-Range` and a strong `ETag`. Later requests send `If-Range`; if the file version changes, reopen the dataset.
4. Disable whole-file HTTP compression for `.topobuf` files, since index offsets reference the raw file and each chunk is already compressed independently.
5. For cross-origin requests, allow the application origin along with `Range` and `If-Range`, and expose `Content-Range`, `ETag`, and `Content-Encoding` to JavaScript.

If the first response comes back with status 200, the SDK downloads the whole file up to a 64 MiB default limit and saves no bandwidth. Fix the server or CDN configuration if you expected byte-range requests.

The first spatial query builds a 16-way tree over chunk bounds in memory. Spatial sorting at write time usually cuts the number of matching chunks, though a view overlapping every chunk still fetches the whole dataset.
