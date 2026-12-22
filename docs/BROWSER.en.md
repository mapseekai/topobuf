# Read a viewport in the browser

[中文浏览器接口](BROWSER.md) · [English quick start](../README.md)

## Build the sample

Install Node.js `24`, pnpm `11.15.1`, and Rust `1.92` or later, then run these commands from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.104 --locked --root .tools
pnpm install --frozen-lockfile
pnpm build:browser
pnpm demo
```

Open `/examples/browser-demo/` on the development server, click **加载样例** to load the built-in file, and select a layer.

## Request visible chunks

Pass `[minX, minY, maxX, maxY]` in the dataset's coordinate reference system (longitude first for EPSG:4326).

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

- Matching chunks can include features outside the viewport, so add a feature filter when you need exact clipping.
- Keep the dataset open across pans and pass an `AbortSignal` to cancel stale reads. Cached compressed frames avoid duplicate downloads.
- Pass a `TopoBufWorkerPool` from `@topobuf/worker` as `backend` to decode off the main thread. Close the dataset before closing the pool.

## Verify your HTTP server

1. Load the `.topobuf` URL with the browser network panel open.
2. Confirm the first request sends `Range: bytes=-24`. The SDK fetches the footer, header, metadata, and index before any geometry.
3. Confirm the server returns `206 Partial Content`, a matching `Content-Range`, and a strong `ETag`. Subsequent requests send `If-Range`.
4. Disable whole-file `Content-Encoding` compression for `.topobuf`, because offsets reference raw file bytes and chunks are already compressed individually.
5. For cross-origin requests, allow `Range` and `If-Range` and expose `Content-Range`, `ETag`, and `Content-Encoding` to JavaScript.

If the initial response returns `200`, the SDK falls back to a full download up to `64 MiB` and saves no bandwidth. The first spatial query builds a lazy 16-way tree in memory over chunk bounds.
