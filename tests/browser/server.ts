import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import type { Plugin } from 'vite';
export function fixtureServer(root: string): Plugin {
  const requests: { token: string; range: string; status: number; bytes: number; ifRange: string }[] = [];
  return { name: 'topobuf-test-ranges', configureServer(server) {
    server.middlewares.use((req, res, next) => {
      const url = new URL(req.url ?? '/', 'http://localhost');
      if (url.pathname === '/__requests') {
        res.setHeader('Content-Type', 'application/json');
        res.end(JSON.stringify(requests.filter(x => x.token === url.searchParams.get('token')))); return;
      }
      const match = /^\/data\/(none|gzip|brotli|zstd|shuffle-zstd|empty|xy|joint)\.topobuf$/.exec(url.pathname);
      if (!match) { next(); return; }
      let bytes = readFileSync(resolve(root, `tests/browser/fixtures/${match[1]}.topobuf`));
      const mode = url.searchParams.get('mode'); const range = String(req.headers.range ?? '');
      if (mode === 'corrupt') {
        bytes = Buffer.from(bytes); const offset = 16 + bytes.readUInt32LE(8) + 32;
        if (offset < bytes.length - 24) bytes[offset] = bytes[offset]! ^ 1;
      }
      const hash = createHash('sha256').update(bytes).digest('hex');
      let etag = `"${hash}"`;
      if (mode === 'weak') etag = `W/${etag}`;
      if (mode === 'change' && range !== 'bytes=-24') etag = '"changed"';
      if (mode !== 'missing') res.setHeader('ETag', etag);
      res.setHeader('Accept-Ranges', 'bytes'); res.setHeader('Cache-Control', 'no-store');
      res.setHeader('Content-Type', 'application/octet-stream');
      res.setHeader('Access-Control-Allow-Origin', '*');
      res.setHeader('Access-Control-Expose-Headers', 'ETag, Content-Range, Content-Length, Accept-Ranges');
      const emit = (status: number, start: number, end: number) => {
        const payload = bytes.subarray(start, end + 1);
        res.statusCode = status;
        if (status === 206) res.setHeader('Content-Range', `bytes ${start + (mode === 'wrong-range' ? 1 : 0)}-${end}/${bytes.length}`);
        if (mode === 'encoded') res.setHeader('Content-Encoding', 'gzip');
        res.setHeader('Content-Length', mode === 'oversized' ? 1024 * 1024 * 1024 : payload.length);
        requests.push({ token: url.searchParams.get('token') ?? '', range, status, bytes: payload.length, ifRange: String(req.headers['if-range'] ?? '') });
        if (requests.length > 10000) requests.splice(0, 1000);
        if (mode === 'slow') setTimeout(() => res.end(payload), 300); else res.end(payload);
      };
      if (mode === '416') { res.statusCode = 416; res.setHeader('Content-Range', `bytes */${bytes.length}`); res.end(); return; }
      if (mode === 'fallback' || mode === 'oversized' || !range) { emit(200, 0, bytes.length - 1); return; }
      if (range === 'bytes=-24') { emit(206, bytes.length - 24, bytes.length - 1); return; }
      const r = /^bytes=(\d+)-(\d+)$/.exec(range);
      if (!r) { res.statusCode = 416; res.end(); return; }
      const start = Number(r[1]); const end = Number(r[2]);
      if (start < 0 || end >= bytes.length || end < start) { res.statusCode = 416; res.end(); return; }
      emit(206, start, end);
    });
  } };
}
