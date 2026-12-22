import { TopoBufDataset, idAt, isValid, propertyAt, visitArc, openSource, HttpRangeSource } from '@topobuf/js';
import type { ChunkView, LayerView, CatalogBytes } from '@topobuf/js';
import { TopoBufWorkerPool } from '@topobuf/worker';
import init from '../../packages/topobuf-js/wasm/topobuf_wasm.js';
function assert(ok: unknown, message: string): asserts ok { if (!ok) throw new Error(message); }
function bits(v: Float64Array, offset: number, dimensions: number): string[] {
  const view = new DataView(v.buffer, v.byteOffset, v.byteLength);
  return Array.from({ length: dimensions }, (_, i) => view.getBigUint64((offset + i) * 8, true).toString(16).padStart(16, '0'));
}
function positions(chunk: ChunkView, l: LayerView, row: number): string[][] {
  const out: string[][] = []; const g = l.geometry; const d = chunk.dimensions;
  const path = (start: number, end: number) => {
    for (let i = start; i < end; i++) visitArc(chunk, g.arcRefs[i]!, (a, offset) => out.push(bits(a, offset, d)), i !== start);
  };
  const ring = (i: number) => path(g.ringOffsets[i]!, g.ringOffsets[i + 1]!);
  for (let i = g.offsets[row]!; i < g.offsets[row + 1]!; i++) {
    if (l.geometryType <= 2) out.push(bits(g.coordinates, i * d, d));
    else if (l.geometryType === 4) path(g.partOffsets[i]!, g.partOffsets[i + 1]!);
    else if (l.geometryType === 5) ring(i);
    else if (l.geometryType === 6) for (let j = g.polygonOffsets[i]!; j < g.polygonOffsets[i + 1]!; j++) ring(j);
  }
  if (l.geometryType === 3) path(g.offsets[row]!, g.offsets[row + 1]!);
  return out;
}
async function catalog(): Promise<{ c: CatalogBytes; frames: Uint8Array[] }> {
  const bytes = new Uint8Array(await (await fetch('/data/none.topobuf?mode=fallback')).arrayBuffer());
  const v = new DataView(bytes.buffer); const meta = v.getUint32(8, true);
  const tail = bytes.length - 24; const indexOffset = v.getBigUint64(tail + 4, true);
  const indexLen = v.getBigUint64(tail + 12, true);
  const frames: Uint8Array[] = []; let offset = 16 + meta;
  while (offset < Number(indexOffset)) {
    const len = 32 + Number(v.getBigUint64(offset + 16, true)); frames.push(bytes.slice(offset, offset + len)); offset += len;
  }
  return { c: { prefix: bytes.slice(0, 16 + meta), footer: bytes.slice(tail), index: bytes.slice(Number(indexOffset), Number(indexOffset + indexLen)), fileSize: BigInt(bytes.length) }, frames };
}
async function roundtrip(codec: string, worker: boolean) {
  const expected = await (await fetch('/tests/browser/fixtures/expected.json')).json();
  const pool = worker ? new TopoBufWorkerPool({ size: 2 }) : undefined;
  const ds = await TopoBufDataset.open(`/data/${codec}.topobuf`, { backend: pool });
  const observed = new Map<string, { null: boolean; bits: string[][] }[]>();
  try {
    assert(ds.metadata().dimensions === 3, 'XYZ lost');
    assert(ds.metadata().crs?.sourceSrid === 910001 && ds.metadata().crs?.epsg === 4326, 'CRS provenance lost');
    assert(ds.metadata().metadata.origin === 'Rust fixtures', 'Metadata lost');
    assert(typeof ds.metadata().layers[0]!.featureCount === 'bigint', 'Feature count is not BigInt');
    for (const l of ds.metadata().layers) observed.set(l.name, []);
    let first: ChunkView | undefined;
    for await (const chunk of ds.readChunks()) {
      first ??= chunk;
      assert(chunk.arcs.coordinates instanceof Float64Array, 'Coordinates are not typed');
      assert(!('features' in chunk.layers[0]!), 'Feature rows were expanded');
      for (const l of chunk.layers) for (let row = 0; row < l.featureCount; row++) {
        observed.get(l.name)![Number(l.rowStart) + row] = { null: !isValid(l.validity, row), bits: positions(chunk, l, row) };
      }
    }
    for (const l of expected) {
      const actual = observed.get(l.name)!;
      assert(actual.length === l.features.length, `Feature count differs for ${l.name}`);
      l.features.forEach((f: { null: boolean; bits: string[][] }, i: number) => {
        assert(actual[i]!.null === f.null, `NULL differs for ${l.name}/${i}`);
        assert(JSON.stringify(actual[i]!.bits) === JSON.stringify(f.bits), `Coordinate bits differ for ${l.name}/${i}`);
      });
    }
    const l = first!.layers[0]!;
    assert(idAt(l.ids, 0, first!.strings) === 18446744073709551615n, 'UINT64 ID rounded');
    const col = (name: string) => l.columns.find(c => c.name === name)!;
    assert(propertyAt(col('i64'), 0, first!.strings) === -9223372036854775808n, 'INT64 rounded');
    assert(propertyAt(col('u64'), 0, first!.strings) === 18446744073709551615n, 'UINT64 rounded');
    assert(col('f32').values instanceof Float32Array, 'Float32 schema lost');
    assert(propertyAt(col('time'), 0, first!.strings) === 1700000000123n, 'Timestamp lost');
    assert(propertyAt(col('bool'), 0, first!.strings) === true, 'Bool invalid');
    assert(propertyAt(col('nullable'), 0, first!.strings) === null, 'Null attribute lost');
    assert(propertyAt(col('nullable'), 1, first!.strings) === undefined, 'Missing attribute lost');
    const before = new Uint8Array(l.geometry.coordinates.buffer).slice();
    const memory = (await init()).memory; memory.grow(1);
    ds.close(); pool?.close();
    assert(before.toString() === new Uint8Array(l.geometry.coordinates.buffer).toString(), 'Owned output detached after growth/close');
    return { layers: observed.size, entries: ds.entries().length, exact: true };
  } finally { ds.close(); pool?.close(); }
}
async function lazy() {
  const token = crypto.randomUUID(); const ds = await TopoBufDataset.open(`/data/none.topobuf?token=${token}`);
  try {
    const before = await (await fetch(`/__requests?token=${token}`)).json();
    assert(before.length === 4, `Catalog should use 4 requests, got ${before.length}`);
    assert(before[0].range === 'bytes=-24', 'Footer was not read first');
    const selected = ds.queryBBox([119, -1, 121, 33]); assert(selected.length < ds.entries().length, 'BBox did not narrow candidates');
    const first = await ds.readChunk(0); first.layers[0]!.geometry.coordinates[0] = 999;
    const again = await ds.readChunk(0); assert(again.layers[0]!.geometry.coordinates[0] !== 999, 'Mutable output polluted cache');
    const after = await (await fetch(`/__requests?token=${token}`)).json();
    assert(after.length === 5, 'Cached chunk caused a second network read');
    assert(after.slice(1).every((x: { ifRange: string }) => x.ifRange.startsWith('"')), 'If-Range not sent');
    return { requests: after.length, cachedBytes: ds.cacheStats.bytes };
  } finally { ds.close(); }
}
async function local() {
  const buffer = await (await fetch('/data/zstd.topobuf?mode=fallback')).arrayBuffer();
  for (const input of [buffer, new Uint8Array(buffer), new Blob([buffer]), new File([buffer], 'test.topobuf')]) {
    const ds = await TopoBufDataset.open(input); assert((await ds.readChunk(0)).dimensions === 3, 'Local source failed'); ds.close();
  }
  const empty = await TopoBufDataset.open('/data/empty.topobuf');
  assert(empty.metadata().dimensions === 3 && empty.entries().length === 0 && empty.metadata().layers.length === 1, 'Empty XYZ lost'); empty.close();
  return true;
}
async function rejects(mode: string) {
  let ds: TopoBufDataset | undefined;
  try {
    ds = await TopoBufDataset.open(`/data/zstd.topobuf?mode=${mode}`);
    if (mode === 'corrupt') await ds.readChunk(0);
  } catch (e) { return String(e); }
  finally { ds?.close(); }
  throw new Error(`Expected rejection: ${mode}`);
}
async function fallback() {
  const ds = await TopoBufDataset.open('/data/zstd.topobuf?mode=fallback');
  try { assert((await ds.readChunk(0)).layers.length > 0, '200 fallback failed'); } finally { ds.close(); }
  const immutable = await TopoBufDataset.open('/data/zstd.topobuf?mode=missing', { source: { allowUnvalidatedRanges: true } });
  immutable.close(); return true;
}
async function limits() {
  let failures = 0;
  for (const limits of [{ maxFeatures: 1 }, { maxCoordinates: 1 }, { maxChunkBytes: 16 }, { maxDecodedBytes: 32 }]) {
    let ds: TopoBufDataset | undefined;
    try { ds = await TopoBufDataset.open('/data/zstd.topobuf', { limits }); for await (const chunk of ds.readChunks()) void chunk; }
    catch { failures++; } finally { ds?.close(); }
  }
  assert(failures === 4, 'A budget was ignored'); return failures;
}
async function cancellation() {
  const controller = new AbortController(); const p = TopoBufDataset.open('/data/zstd.topobuf?mode=slow', { signal: controller.signal });
  controller.abort(); const r = await Promise.allSettled([p]); assert(r[0]!.status === 'rejected', 'Fetch abort ignored');
  const timeout = await Promise.allSettled([TopoBufDataset.open('/data/zstd.topobuf?mode=slow', { source: { timeoutMs: 10 } })]);
  assert(timeout[0]!.status === 'rejected', 'HTTP timeout ignored'); return true;
}
async function workers() {
  const { c, frames } = await catalog(); const pool = new TopoBufWorkerPool({ size: 1, maxQueuedJobs: 1 });
  const session = await pool.open(c, {});
  try {
    const controller = new AbortController(); const cancelled = session.decodeChunk(0, frames[0]!, controller.signal);
    controller.abort(); const r = await Promise.allSettled([cancelled]); assert(r[0]!.status === 'rejected', 'Active decode was not cancelled');
    const next = await session.decodeChunk(0, frames[0]!); assert(next.layers.length > 0, 'Worker did not recover after cancellation');
    const a = session.decodeChunk(0, frames[0]!); const b = session.decodeChunk(0, frames[0]!); const overflow = session.decodeChunk(0, frames[0]!);
    const results = await Promise.allSettled([a, b, overflow]);
    assert(results[0]!.status === 'fulfilled' && results[1]!.status === 'fulfilled' && results[2]!.status === 'rejected', 'Queue bound not enforced');
    assert(pool.stats.inputBytes === 0 && frames[0]!.byteLength > 0, 'Input ownership/accounting invalid');
    const pending = Promise.allSettled([session.decodeChunk(0, frames[0]!), session.decodeChunk(0, frames[0]!)]);
    session.close(); assert((await pending).every(x => x.status === 'rejected'), 'Close left pending jobs');
  } finally { session.close(); pool.close(); }
  const small = new TopoBufWorkerPool({ size: 1, maxInputBytes: 32 }); const s = await small.open(c, {});
  try { assert((await Promise.allSettled([s.decodeChunk(0, frames[0]!)]))[0]!.status === 'rejected', 'Input byte limit ignored'); }
  finally { s.close(); small.close(); }
  return true;
}
async function bigOffsets() {
  const size = (1n << 54n) + 40n; const seen: string[] = [];
  const fakeFetch = (async (_url: unknown, init?: RequestInit) => {
    const range = new Headers(init?.headers).get('Range')!; seen.push(range);
    const start = range === 'bytes=-24' ? size - 24n : 9007199254740993n;
    const length = range === 'bytes=-24' ? 24 : 4;
    return new Response(new Uint8Array(length), { status: 206, headers: { 'Content-Range': `bytes ${start}-${start + BigInt(length) - 1n}/${size}`, ETag: '"large"', 'Content-Length': String(length) } });
  }) as typeof fetch;
  const src = await HttpRangeSource.open('/virtual', { fetch: fakeFetch });
  await src.read(9007199254740993n, 4); src.close();
  assert(seen[1] === 'bytes=9007199254740993-9007199254740996', '64-bit offset rounded'); return true;
}
Object.assign(window, { topobufTests: { roundtrip, lazy, local, rejects, fallback, limits, cancellation, workers, bigOffsets } });

async function xyTest(worker: boolean) {
  const pool = worker ? new TopoBufWorkerPool({ size: 1 }) : undefined;
  const ds = await TopoBufDataset.open('/data/xy.topobuf', { backend: pool });
  try {
    const chunk = await ds.readChunk(0);
    assert(chunk.dimensions === 2, 'XY dimension lost');
    const coords = positions(chunk, chunk.layers[0]!, 0);
    assert(JSON.stringify(coords) === JSON.stringify([['3fb999999999999a', '8000000000000000'], ['3fb999999999999b', '0000000000000001']]), 'XY bits changed');
    return true;
  } finally { ds.close(); pool?.close(); }
}
Object.assign((window as any).topobufTests, { xyTest });

async function jointTest(worker: boolean) {
  const pool = worker ? new TopoBufWorkerPool({ size: 1 }) : undefined;
  const ds = await TopoBufDataset.open('/data/joint.topobuf', { backend: pool });
  try {
    const chunk = await ds.readChunk(0);
    return chunk.layers.map(layer => ({
      refs: Array.from(layer.geometry.arcRefs),
      bits: positions(chunk, layer, 0),
    }));
  } finally { ds.close(); pool?.close(); }
}
Object.assign((window as any).topobufTests, { jointTest });
