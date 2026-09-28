import http from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const counts = new Map();
const server = http.createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://127.0.0.1');
    const relative = decodeURIComponent(url.pathname === '/' ? '/examples/browser-demo/index.html' : url.pathname);
    const file = path.resolve(root, `.${relative}`);
    if (!file.startsWith(root + path.sep)) { res.writeHead(403).end(); return; }
    const info = await stat(file); if (!info.isFile()) { res.writeHead(404).end(); return; }
    const bytes = await readFile(file);
    const mode = url.searchParams.get('mode');
    const count = (counts.get(req.url) ?? 0) + 1; counts.set(req.url, count);
    const etag = '"' + createHash('sha256').update(bytes).digest('hex') + (mode === 'changed' && count > 1 ? '-changed' : '') + '"';
    const ext = path.extname(file);
    res.setHeader('Content-Type', ({ '.js': 'text/javascript', '.mjs': 'text/javascript', '.html': 'text/html', '.wasm': 'application/wasm', '.json': 'application/json' })[ext] ?? 'application/octet-stream');
    res.setHeader('Cache-Control', 'no-store');
    if (mode !== 'noetag') res.setHeader('ETag', etag);
    res.setHeader('Accept-Ranges', 'bytes');
    res.setHeader('Access-Control-Allow-Origin', '*');
    res.setHeader('Access-Control-Expose-Headers', 'ETag,Content-Range,Content-Length,Accept-Ranges');
    const match = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? '');
    if (match && mode !== 'norange' && (!req.headers['if-range'] || req.headers['if-range'] === etag)) {
      let start, end;
      if (!match[1]) { end = bytes.length - 1; start = Math.max(0, bytes.length - Number(match[2])); }
      else { start = Number(match[1]); end = match[2] ? Number(match[2]) : bytes.length - 1; }
      if (start < 0 || end < start || start >= bytes.length || end >= bytes.length) { res.writeHead(416, { 'Content-Range': `bytes */${bytes.length}` }).end(); return; }
      if (url.searchParams.has('delay') && bytes.subarray(start, start + 4).toString() === 'TCHK') await new Promise(resolve => setTimeout(resolve, Number(url.searchParams.get('delay'))));
      if (res.destroyed) return;
      let body = bytes.subarray(start, end + 1);
      if (mode === 'badcrc' && body.subarray(0, 4).toString() === 'TCHK') { body = Buffer.from(body); body[24] ^= 1; }
      res.writeHead(206, { 'Content-Range': `bytes ${start + (mode === 'badrange' ? 1 : 0)}-${end}/${bytes.length}`, 'Content-Length': body.length }); res.end(body);
    } else { res.writeHead(200, { 'Content-Length': bytes.length }); res.end(bytes); }
  } catch { res.writeHead(404).end('Not found'); }
});
const port = Number(process.env.PORT ?? 4178);
server.listen(port, '127.0.0.1', () => console.log(`TopoBuf demo: http://127.0.0.1:${port}`));
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => server.close(() => process.exit(0)));
