import { TopoBufError } from '@topobuf/js';
import type { CatalogBytes, ChunkView, DecodeLimits, DecoderBackend, DecoderSession } from '@topobuf/js';
export interface WorkerPoolOptions {
  size?: number; maxQueuedJobs?: number; maxInputBytes?: number;
  timeoutMs?: number; initTimeoutMs?: number;
  /** Override for CSP/bundler deployment; must create a module Worker running entry.js. */
  workerFactory?: () => Worker;
}
function option(v: number, min: number, max: number, name: string): number {
  if (!Number.isSafeInteger(v) || v < min || v > max) throw new TopoBufError('OPTIONS', `${name} is out of range`);
  return v;
}
function abortError(signal?: AbortSignal): unknown { return signal?.reason ?? new DOMException('Aborted', 'AbortError'); }
interface Job {
  id: number; position: number; frame: Uint8Array; bytes: number;
  resolve: (v: ChunkView) => void; reject: (e: unknown) => void;
  cleanup: () => void; timer?: ReturnType<typeof setTimeout>; settled: boolean;
}
interface Slot { worker?: Worker; ready: boolean; job?: Job; readyReject?: (e: unknown) => void }
class PoolSession implements DecoderSession {
  private readonly slots: Slot[]; private readonly queue: Job[] = [];
  private held = 0; private nextId = 1; private closed = false;
  constructor(private readonly catalog: CatalogBytes, private readonly limits: DecodeLimits,
    private readonly options: Required<Omit<WorkerPoolOptions, 'workerFactory'>> & { workerFactory: () => Worker },
    private readonly onClose: () => void) {
    this.slots = Array.from({ length: options.size }, () => ({ ready: false }));
    const size = catalog.prefix.byteLength + catalog.footer.byteLength + catalog.index.byteLength;
    if (size > 128 * 1024 * 1024) throw new TopoBufError('BUDGET', 'Worker catalog is too large');
  }
  async start(signal?: AbortSignal): Promise<void> {
    if (signal?.aborted) { this.close(); throw abortError(signal); }
    const onAbort = () => this.close(); signal?.addEventListener('abort', onAbort, { once: true });
    try { await Promise.all(this.slots.map(s => this.initialize(s))); }
    catch (e) { this.close(); throw signal?.aborted ? abortError(signal) : e; }
    finally { signal?.removeEventListener('abort', onAbort); }
  }
  private initialize(slot: Slot): Promise<void> {
    if (this.closed) return Promise.reject(new TopoBufError('CLOSED', 'Worker session is closed'));
    slot.ready = false;
    return new Promise((resolve, reject) => {
      let worker: Worker;
      try { worker = this.options.workerFactory(); } catch (e) { reject(e); return; }
      slot.worker = worker;
      const timer = setTimeout(() => fail(new TopoBufError('TIMEOUT', 'Worker initialization timed out')), this.options.initTimeoutMs);
      const fail = (e: unknown) => { clearTimeout(timer); slot.readyReject = undefined; reject(e); };
      slot.readyReject = fail;
      worker.onerror = event => {
        event.preventDefault(); if (slot.worker !== worker) return;
        this.fail(new TopoBufError('WORKER', event.message || 'Worker failed'));
      };
      worker.onmessageerror = () => this.fail(new TopoBufError('WORKER', 'Worker message could not be decoded'));
      worker.onmessage = ({ data }) => {
        if (this.closed || slot.worker !== worker) return;
        if (!slot.ready) {
          if (data.type === 'ready') { clearTimeout(timer); slot.readyReject = undefined; slot.ready = true; resolve(); this.pump(); }
          else fail(new TopoBufError('WORKER', data.message ?? 'Invalid worker initialization reply'));
          return;
        }
        const job = slot.job;
        if (!job || data.id !== job.id) { this.fail(new TopoBufError('WORKER', 'Unexpected worker response ID')); return; }
        slot.job = undefined;
        if (data.type === 'decoded') this.settle(job, undefined, data.chunk as ChunkView);
        else this.settle(job, new TopoBufError('DECODE', data.message ?? 'Worker decode failed'));
        if (data.fatal) this.recycle(slot); else this.pump();
      };
      try { worker.postMessage({ type: 'init', catalog: this.catalog, limits: this.limits }); }
      catch (e) { fail(e); }
    });
  }
  decodeChunk(position: number, frame: Uint8Array, signal?: AbortSignal): Promise<ChunkView> {
    if (this.closed) return Promise.reject(new TopoBufError('CLOSED', 'Worker session is closed'));
    if (signal?.aborted) return Promise.reject(abortError(signal));
    if (!Number.isInteger(position) || position < 0 || position > 0xffffffff) return Promise.reject(new TopoBufError('OPTIONS', 'Invalid chunk position'));
    if (this.queue.length >= this.options.maxQueuedJobs && !this.slots.some(s => s.ready && !s.job))
      return Promise.reject(new TopoBufError('QUEUE_FULL', 'Worker queue is full'));
    const bytes = frame.byteLength;
    if (bytes < 32 || this.held + bytes > this.options.maxInputBytes)
      return Promise.reject(new TopoBufError('BUDGET', 'Worker input byte budget exceeded'));
    this.held += bytes;
    return new Promise((resolve, reject) => {
      let copy: Uint8Array;
      try { copy = frame.slice(); } catch (e) { this.held -= bytes; reject(e); return; }
      const job: Job = { id: this.nextId++, position, frame: copy, bytes, resolve, reject, settled: false,
        cleanup: () => signal?.removeEventListener('abort', onAbort) };
      const onAbort = () => {
        const index = this.queue.indexOf(job); if (index >= 0) this.queue.splice(index, 1);
        const slot = this.slots.find(s => s.job === job);
        if (slot) slot.job = undefined;
        this.settle(job, abortError(signal));
        if (slot) this.recycle(slot); else this.pump();
      };
      signal?.addEventListener('abort', onAbort, { once: true });
      this.queue.push(job); this.pump();
    });
  }
  private settle(job: Job, error?: unknown, value?: ChunkView): void {
    if (job.settled) return; job.settled = true;
    clearTimeout(job.timer); job.cleanup(); this.held -= job.bytes;
    if (error !== undefined) job.reject(error); else job.resolve(value!);
  }
  private pump(): void {
    if (this.closed) return;
    for (const slot of this.slots) {
      if (!slot.ready || slot.job || !slot.worker) continue;
      const job = this.queue.shift(); if (!job) break;
      slot.job = job;
      job.timer = setTimeout(() => {
        if (slot.job !== job) return; slot.job = undefined;
        this.settle(job, new TopoBufError('TIMEOUT', 'Worker decode timed out')); this.recycle(slot);
      }, this.options.timeoutMs);
      try { slot.worker.postMessage({ type: 'decode', id: job.id, position: job.position, frame: job.frame }, [job.frame.buffer as ArrayBuffer]); }
      catch (e) { slot.job = undefined; this.settle(job, e); this.recycle(slot); }
    }
  }
  private recycle(slot: Slot): void {
    slot.ready = false; slot.worker?.terminate(); slot.worker = undefined;
    if (!this.closed) void this.initialize(slot).then(() => this.pump()).catch(e => this.fail(e));
  }
  private fail(error: unknown): void {
    for (const job of this.queue.splice(0)) this.settle(job, error);
    for (const slot of this.slots) if (slot.job) { this.settle(slot.job, error); slot.job = undefined; }
    this.close();
  }
  get stats(): { workers: number; active: number; queued: number; inputBytes: number } {
    return { workers: this.slots.filter(s => !!s.worker).length, active: this.slots.filter(s => !!s.job).length, queued: this.queue.length, inputBytes: this.held };
  }
  close(): void {
    if (this.closed) return; this.closed = true;
    const e = new TopoBufError('CLOSED', 'Worker session is closed');
    for (const job of this.queue.splice(0)) this.settle(job, e);
    for (const slot of this.slots) {
      slot.readyReject?.(e); slot.readyReject = undefined;
      if (slot.job) this.settle(slot.job, e);
      slot.job = undefined; slot.ready = false; slot.worker?.terminate(); slot.worker = undefined;
    }
    this.onClose();
  }
}
/** One active dataset session per pool. close() terminates every Worker. */
export class TopoBufWorkerPool implements DecoderBackend {
  private active: PoolSession | undefined; private closed = false;
  private readonly options: Required<Omit<WorkerPoolOptions, 'workerFactory'>> & { workerFactory: () => Worker };
  constructor(options: WorkerPoolOptions = {}) {
    this.options = {
      size: option(options.size ?? 2, 1, 8, 'size'),
      maxQueuedJobs: option(options.maxQueuedJobs ?? 16, 0, 1024, 'maxQueuedJobs'),
      maxInputBytes: option(options.maxInputBytes ?? 64 * 1024 * 1024, 32, 512 * 1024 * 1024, 'maxInputBytes'),
      timeoutMs: option(options.timeoutMs ?? 30_000, 1, 300_000, 'timeoutMs'),
      initTimeoutMs: option(options.initTimeoutMs ?? 30_000, 1, 300_000, 'initTimeoutMs'),
      workerFactory: options.workerFactory ?? (() => new Worker(new URL('./entry.js', import.meta.url), { type: 'module' })),
    };
  }
  async open(catalog: CatalogBytes, limits: DecodeLimits, signal?: AbortSignal): Promise<DecoderSession> {
    if (this.closed || this.active) throw new TopoBufError('STATE', 'Pool is closed or already has an active dataset');
    const catalogBytes = catalog.prefix.byteLength + catalog.footer.byteLength + catalog.index.byteLength;
    if (catalogBytes > 128 * 1024 * 1024 || catalog.footer.byteLength !== 24 || catalog.prefix.byteLength < 16)
      throw new TopoBufError('BUDGET', 'Worker catalog exceeds limits');
    // Retain an immutable copy for worker restarts, not caller-owned buffers.
    const owned = { ...catalog, prefix: catalog.prefix.slice(), footer: catalog.footer.slice(), index: catalog.index.slice() };
    const session = new PoolSession(owned, { ...limits }, this.options, () => { if (this.active === session) this.active = undefined; });
    this.active = session;
    try { await session.start(signal); return session; } catch (e) { session.close(); throw e; }
  }
  get stats(): { workers: number; active: number; queued: number; inputBytes: number } {
    return this.active?.stats ?? { workers: 0, active: 0, queued: 0, inputBytes: 0 };
  }
  close(): void { this.closed = true; this.active?.close(); }
}
