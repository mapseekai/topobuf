import { createRequire } from 'node:module';
import { copyFileSync, mkdirSync, realpathSync } from 'node:fs';
import { resolve } from 'node:path';
const require = createRequire(realpathSync(resolve('node_modules/vite/package.json')));
const { build } = require('esbuild');
mkdirSync('out/browser-audit', { recursive: true });
await build({ entryPoints: ['packages/topobuf-worker/src/entry.ts'], bundle: true, format: 'esm', platform: 'browser', target: 'es2022', outfile: 'out/browser-audit/entry.js' });
copyFileSync('packages/topobuf-js/wasm/topobuf_wasm_bg.wasm', 'out/browser-audit/topobuf_wasm_bg.wasm');
