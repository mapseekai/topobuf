import { aborted, check, integer, TopoBufError } from './errors.js';
export interface SourceOptions {
  headers?: HeadersInit; credentials?: RequestCredentials; timeoutMs?: number;
  /** Initial HTTP 200 fallback and ArrayBuffer input cap; default 64 MiB. */
  maxFullDownloadBytes?: number;
  /** Opt in only for externally immutable URLs when strong ETag is unavailable. */
  allowUnvalidatedRanges?: boolean;
  fetch?: typeof globalThis.fetch;
}
export interface ByteSource {
  readonly size: bigint; readonly footer: Uint8Array;
  read(offset: bigint, length: number, signal?: AbortSignal): Promise<Uint8Array>;
  close(): void;
}
export type Input = string | URL | Blob | ArrayBuffer | Uint8Array;
function span(size: bigint, offset: bigint, length: number): void {
  integer(length, 0, 128 * 1024 * 1024 + 1056, 'read length');
  check(offset >= 0n && offset + BigInt(length) <= size, 'RANGE', 'Read is outside file bounds');
}
class LocalSource implements ByteSource {
  readonly size: bigint; private closed = false;
  private constructor(private data: Blob | Uint8Array, readonly footer: Uint8Array) {
    this.size = BigInt(data instanceof Blob ? data.size : data.byteLength);
  }
  static async open(input: Blob | ArrayBuffer | Uint8Array, cap: number, signal?: AbortSignal): Promise<LocalSource> {
    aborted(signal);
    let data: Blob | Uint8Array;
    if (input instanceof Blob) data = input;
    else {
      const view = input instanceof Uint8Array ? input : new Uint8Array(input);
      check(view.buffer instanceof ArrayBuffer, 'INPUT', 'Shared buffers are not accepted');
      check(view.byteLength <= cap, 'BUDGET', 'In-memory file exceeds maxFullDownloadBytes; use Blob');
      data = view.slice();
    }
    const size = data instanceof Blob ? data.size : data.byteLength;
    check(size >= 40, 'FORMAT', 'File is too short');
    const footer = data instanceof Blob ? new Uint8Array(await data.slice(size - 24).arrayBuffer()) : data.slice(-24);
    aborted(signal); return new LocalSource(data, footer);
  }
  async read(offset: bigint, length: number, signal?: AbortSignal): Promise<Uint8Array> {
    aborted(signal); check(!this.closed, 'CLOSED', 'Source is closed'); span(this.size, offset, length);
    const start = Number(offset);
    const out = this.data instanceof Blob
      ? new Uint8Array(await this.data.slice(start, start + length).arrayBuffer())
      : this.data.slice(start, start + length);
    aborted(signal); check(!this.closed, 'CLOSED', 'Source is closed'); return out;
  }
  close(): void { this.closed = true; this.data = new Uint8Array(); }
}
async function body(response: Response, cap: number, exact?: number): Promise<Uint8Array> {
  const h = response.headers.get('Content-Length');
  if (h !== null) {
    check(/^\d+$/.test(h), 'HTTP', 'Invalid Content-Length');
    check(BigInt(h) <= BigInt(cap), 'BUDGET', 'HTTP body exceeds byte budget');
    if (exact !== undefined) check(BigInt(h) === BigInt(exact), 'HTTP', 'Content-Length mismatch');
  }
  check(response.body, 'HTTP', 'Response has no body');
  const reader = response.body.getReader();
  const parts: Uint8Array[] = []; let total = 0;
  try {
    for (;;) {
      const item = await reader.read(); if (item.done) break;
      total += item.value.byteLength; check(total <= cap, 'BUDGET', 'HTTP body exceeded byte budget while streaming');
      parts.push(item.value);
    }
  } catch (e) { await reader.cancel().catch(() => undefined); throw e; }
  finally { reader.releaseLock(); }
  check(exact === undefined || total === exact, 'HTTP', 'Truncated or oversized range response');
  check(h === null || BigInt(h) === BigInt(total), 'HTTP', 'HTTP body length mismatch');
  const out = new Uint8Array(total); let offset = 0;
  for (const part of parts) { out.set(part, offset); offset += part.byteLength; }
  return out;
}
function contentRange(response: Response): { start: bigint; end: bigint; size: bigint } {
  const match = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(response.headers.get('Content-Range') ?? '');
  check(match, 'HTTP', 'Missing or invalid Content-Range (expose it through CORS)');
  const start = BigInt(match[1]!); const end = BigInt(match[2]!); const size = BigInt(match[3]!);
  check(start <= end && end < size && size <= 0xffffffffffffffffn, 'HTTP', 'Invalid range coordinates');
  return { start, end, size };
}
export class HttpRangeSource implements ByteSource {
  private sizeValue = 0n; private tail: Uint8Array = new Uint8Array(); private full: Uint8Array | undefined;
  private etag: string | null = null; private readonly lifetime = new AbortController();
  private readonly cap: number; private readonly timeout: number;
  private constructor(private readonly url: string, private readonly options: SourceOptions) {
    this.cap = integer(options.maxFullDownloadBytes ?? 64 * 1024 * 1024, 40, 512 * 1024 * 1024, 'maxFullDownloadBytes');
    this.timeout = integer(options.timeoutMs ?? 30_000, 1, 300_000, 'timeoutMs');
  }
  get size(): bigint { return this.sizeValue; }
  get footer(): Uint8Array { return this.tail.slice(); }
  static async open(url: string, options: SourceOptions, signal?: AbortSignal): Promise<HttpRangeSource> {
    const source = new HttpRangeSource(url, options);
    try {
      await source.request('bytes=-24', signal, async response => {
        if (response.status === 200) {
          source.full = await body(response, source.cap);
          check(source.full.byteLength >= 40, 'FORMAT', 'File is too short');
          source.sizeValue = BigInt(source.full.byteLength); source.tail = source.full.slice(-24); return;
        }
        check(response.status === 206, 'HTTP', `Expected 200/206; received ${response.status}`);
        const r = contentRange(response);
        check(r.size >= 40n && r.end === r.size - 1n && r.start === r.size - 24n, 'HTTP', 'Footer response range mismatch');
        const etag = response.headers.get('ETag');
        if (etag && /^"[^"\r\n]*"$/.test(etag)) source.etag = etag;
        check(source.etag || options.allowUnvalidatedRanges === true, 'CONSISTENCY', 'Range reads require a strong ETag; expose ETag through CORS or explicitly use an immutable URL');
        source.sizeValue = r.size; source.tail = await body(response, 24, 24);
      });
      return source;
    } catch (e) { source.close(); throw e; }
  }
  private async request<T>(range: string, signal: AbortSignal | undefined, consume: (r: Response) => Promise<T>): Promise<T> {
    aborted(signal); aborted(this.lifetime.signal);
    const controller = new AbortController(); const signals = [this.lifetime.signal, signal].filter((s): s is AbortSignal => !!s);
    const listeners = signals.map(s => { const f = () => controller.abort(s.reason); s.addEventListener('abort', f, { once: true }); return f; });
    const timer = setTimeout(() => controller.abort(new DOMException('HTTP timeout', 'TimeoutError')), this.timeout);
    let response: Response | undefined;
    try {
      const headers = new Headers(this.options.headers);
      check(!headers.has('Range') && !headers.has('If-Range'), 'OPTIONS', 'Range headers are managed by TopoBuf');
      headers.set('Range', range); if (this.etag) headers.set('If-Range', this.etag);
      response = await (this.options.fetch ?? globalThis.fetch)(this.url, {
        headers, signal: controller.signal, credentials: this.options.credentials ?? 'same-origin', cache: 'no-store',
      });
      const encoding = response.headers.get('Content-Encoding');
      check(!encoding || encoding === 'identity', 'HTTP', 'Whole-file Content-Encoding is incompatible with file byte offsets');
      return await consume(response);
    } catch (e) { await response?.body?.cancel().catch(() => undefined); throw e; }
    finally { clearTimeout(timer); signals.forEach((s, i) => s.removeEventListener('abort', listeners[i]!)); }
  }
  async read(offset: bigint, length: number, signal?: AbortSignal): Promise<Uint8Array> {
    aborted(signal); aborted(this.lifetime.signal); span(this.size, offset, length);
    if (!length) return new Uint8Array();
    if (this.full) return this.full.slice(Number(offset), Number(offset) + length);
    if (offset === this.size - 24n && length === 24) return this.tail.slice();
    return this.request(`bytes=${offset}-${offset + BigInt(length) - 1n}`, signal, async response => {
      check(response.status === 206, 'CONSISTENCY', `Range response changed (${response.status}); reopen the dataset`);
      if (this.etag) check(response.headers.get('ETag') === this.etag, 'CONSISTENCY', 'ETag changed; reopen the dataset');
      const r = contentRange(response);
      check(r.size === this.size && r.start === offset && r.end === offset + BigInt(length) - 1n, 'HTTP', 'Content-Range does not match request');
      return body(response, length, length);
    });
  }
  close(): void { this.lifetime.abort(new TopoBufError('CLOSED', 'Source is closed')); this.full = undefined; this.tail = new Uint8Array(); }
}
export async function openSource(input: Input, options: SourceOptions = {}, signal?: AbortSignal): Promise<ByteSource> {
  if (typeof input === 'string' || input instanceof URL) return HttpRangeSource.open(String(input), options, signal);
  return LocalSource.open(input, integer(options.maxFullDownloadBytes ?? 64 * 1024 * 1024, 40, 512 * 1024 * 1024, 'maxFullDownloadBytes'), signal);
}
