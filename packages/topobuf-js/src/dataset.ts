import { aborted, check, integer, safeNumber } from './errors.js';
import { FrameCache } from './cache.js';
import { Gate } from './gate.js';
import { openSource, type ByteSource, type Input, type SourceOptions } from './source.js';
import { catalogInfo, footerInfo, headerLength, openWasmCatalog, WasmBackend } from './wasm.js';
import type { BBox, CatalogBytes, ChunkEntry, ChunkView, DecodeLimits, DecoderBackend, DecoderSession, Metadata } from './types.js';
export interface OpenOptions {
  backend?: DecoderBackend; limits?: DecodeLimits; source?: SourceOptions;
  cacheBytes?: number; maxConcurrentReads?: number; maxQueuedReads?: number; signal?: AbortSignal;
}
export class TopoBufDataset {
  private closed = false; private readonly cache: FrameCache; private readonly gate: Gate;
  private constructor(private readonly source: ByteSource, private readonly info: Metadata,
    private readonly chunks: readonly ChunkEntry[], private readonly decoder: DecoderSession, options: OpenOptions) {
    this.cache = new FrameCache(options.cacheBytes ?? 16 * 1024 * 1024);
    this.gate = new Gate(options.maxConcurrentReads ?? 2, options.maxQueuedReads ?? 16);
  }
  static async open(input: Input, options: OpenOptions = {}): Promise<TopoBufDataset> {
    aborted(options.signal);
    integer(options.cacheBytes ?? 16 * 1024 * 1024, 0, 512 * 1024 * 1024, 'cacheBytes');
    integer(options.maxConcurrentReads ?? 2, 1, 32, 'maxConcurrentReads');
    integer(options.maxQueuedReads ?? 16, 0, 1024, 'maxQueuedReads');
    const limits = { ...options.limits }; const source = await openSource(input, options.source, options.signal);
    let session: DecoderSession | undefined;
    try {
      const header = await source.read(0n, 16, options.signal);
      const n = await headerLength(header, limits);
      const footer = source.footer; const f = await footerInfo(footer, source.size, limits);
      const catalog: CatalogBytes = {
        prefix: await source.read(0n, n + 16, options.signal), footer,
        index: await source.read(f.index_offset, safeNumber(f.index_length, 'index length'), options.signal), fileSize: source.size,
      };
      const inspector = await openWasmCatalog(catalog, limits);
      let info: ReturnType<typeof catalogInfo>;
      try { info = catalogInfo(inspector); } finally { inspector.free(); }
      session = await (options.backend ?? new WasmBackend()).open(catalog, limits, options.signal);
      aborted(options.signal); return new TopoBufDataset(source, info.metadata, info.entries, session, options);
    } catch (e) { session?.close(); source.close(); throw e; }
  }
  metadata(): Metadata { return this.info; }
  entries(): readonly ChunkEntry[] { return this.chunks; }
  get fileSize(): bigint { return this.source.size; }
  get cacheStats(): { bytes: number; entries: number } { return this.cache.stats; }
  queryBBox(bbox: BBox): readonly ChunkEntry[] {
    check(!this.closed, 'CLOSED', 'Dataset is closed');
    check(bbox.length === 4 && bbox.every(Number.isFinite) && bbox[0] <= bbox[2] && bbox[1] <= bbox[3], 'BBOX', 'Invalid bbox');
    return this.chunks.filter(e => e.bbox && e.bbox.min[0]! <= bbox[2] && e.bbox.max[0]! >= bbox[0]
      && e.bbox.min[1]! <= bbox[3] && e.bbox.max[1]! >= bbox[1]);
  }
  async readChunk(position: number, options: { signal?: AbortSignal } = {}): Promise<ChunkView> {
    integer(position, 0, this.chunks.length - 1, 'chunk position');
    const release = await this.gate.acquire(options.signal);
    try {
      aborted(options.signal); check(!this.closed, 'CLOSED', 'Dataset is closed');
      const entry = this.chunks[position]!;
      let frame = this.cache.get(position);
      if (!frame) {
        frame = await this.source.read(entry.offset, safeNumber(entry.length, 'frame length'), options.signal);
        check(!this.closed, 'CLOSED', 'Dataset is closed'); this.cache.put(position, frame);
      }
      return await this.decoder.decodeChunk(position, frame, options.signal);
    } finally { release(); }
  }
  async *readChunks(options: { bbox?: BBox; signal?: AbortSignal } = {}): AsyncGenerator<ChunkView> {
    for (const entry of options.bbox ? this.queryBBox(options.bbox) : this.chunks) yield await this.readChunk(entry.position, options);
  }
  close(): void {
    if (this.closed) return; this.closed = true;
    this.gate.close(); this.source.close(); this.decoder.close(); this.cache.clear();
  }
}
