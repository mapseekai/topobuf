import { defineConfig } from 'vite';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { fixtureServer } from '../../tests/browser/server';
const root = fileURLToPath(new URL('../../', import.meta.url));
export default defineConfig({
  root, plugins: [fixtureServer(root)],
  optimizeDeps: { exclude: ['@topobuf/js', '@topobuf/worker'] },
  worker: { format: 'es' },
  server: { host: '127.0.0.1', port: Number(process.env.TOPOBUF_BROWSER_PORT ?? 5198), strictPort: true, open: false },
  build: { outDir: 'examples/browser-demo/dist', emptyOutDir: true, rollupOptions: { input: resolve(root, 'examples/browser-demo/index.html') } },
});
