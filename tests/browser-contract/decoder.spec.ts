import { test, expect } from '@playwright/test';
test.beforeEach(async ({ page }) => { await page.goto('/tests/browser-contract/audit.html'); });
for (const codec of ['none', 'gzip', 'brotli', 'zstd']) {
  test(`Rust → WASM ${codec}: Float64 bits, BigInt, columns, ownership`, async ({ page }) => {
    const result = await page.evaluate(async codec => {
      const sdk = await import('/packages/topobuf-js/dist/index.js');
      const expected = await (await fetch('/examples/browser-demo/data/expected.json')).json();
      const dataset = await sdk.TopoBufDataset.open(`/examples/browser-demo/data/${codec}.topobuf`);
      const metadata = dataset.metadata();
      const c = await dataset.readChunk(0);
      const layer = c.layers[0]; const coordinates = layer.geometry.coordinates;
      const toBits = (v: Float64Array) => [...new BigUint64Array(v.buffer, v.byteOffset, v.length)].map(n => n.toString(16).padStart(16, '0'));
      const bits = toBits(coordinates);
      const id = layer.ids.values[0].toString();
      const label = sdk.propertyAt(layer.columns.find(c => c.name === 'label'), 0, c.strings);
      const nullable = sdk.propertyAt(layer.columns.find(c => c.name === 'nullable'), 0, c.strings);
      const missing = layer.columns.find(c => c.name === 'absent');
      const second = await dataset.readChunk(1);
      const polygon = await dataset.readChunk(2);
      const again = await dataset.readChunk(0); again.layers[0].geometry.coordinates[0] = 0;
      const firstStillValid = JSON.stringify(toBits(coordinates)) === JSON.stringify(bits);
      const snapshot = dataset.metadata(); try { snapshot.layers.length = 0; } catch {}
      const immutable = dataset.metadata().layers.length === 3;
      dataset.close();
      const afterFree = JSON.stringify(toBits(coordinates)) === JSON.stringify(bits);
      return { bits, expected: expected.points, id, expectedId: expected.id, label, nullable, missing: missing === undefined,
        types: coordinates instanceof Float64Array && c.arcs.offsets instanceof Uint32Array,
        featureCountType: typeof metadata.layers[0].featureCount, rowType: typeof layer.rowStart,
        metadata: metadata.metadata.source, empty: second.layers[0].geometry.coordinates.length,
        polygons: polygon.layers[0].featureCount, refs: polygon.layers[0].geometry.arcRefs.length,
        firstStillValid, afterFree, immutable };
    }, codec);
    expect(result.bits).toEqual(result.expected); expect(result.id).toBe(result.expectedId);
    expect(result.label).toBe('测点'); expect(result.nullable).toBeNull(); expect(result.missing).toBe(true);
    expect(result.types).toBe(true); expect(result.featureCountType).toBe('bigint'); expect(result.rowType).toBe('bigint');
    expect(result.metadata).toBe('rust-browser-test'); expect(result.empty).toBe(0); expect(result.polygons).toBe(2);
    expect(result.refs).toBeGreaterThan(0); expect(result.firstStillValid && result.afterFree && result.immutable).toBe(true);
  });
}
test('Range fetches selected chunk and caches only compressed frames', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { TopoBufDataset } = await import('/packages/topobuf-js/dist/index.js');
    const reads: string[] = [];
    const source = { fetch: async (url, init) => { reads.push(new Headers(init?.headers).get('Range') ?? ''); return fetch(url, init); } };
    const ds = await TopoBufDataset.open('/examples/browser-demo/data/zstd.topobuf', { source }); const before = reads.length;
    const selected = ds.queryBBox([0.1, 0.1, 1.9, 0.9]).map(e => e.position);
    await ds.readChunk(selected[0]); const after = reads.length; await ds.readChunk(selected[0]);
    const cached = after === reads.length; ds.close(); return { selected, before, after, cached };
  });
  expect(result.selected).toEqual([2]); expect(result.after - result.before).toBe(1); expect(result.cached).toBe(true);
});
test('ArrayBuffer, subarray and Blob input use the same decoder', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { TopoBufDataset } = await import('/packages/topobuf-js/dist/index.js');
    const b = new Uint8Array(await (await fetch('/examples/browser-demo/data/brotli.topobuf')).arrayBuffer());
    const padded = new Uint8Array(b.length + 11); padded.set(b, 7);
    const counts = [];
    for (const input of [b.buffer, padded.subarray(7, 7 + b.length), new Blob([b])]) {
      const ds = await TopoBufDataset.open(input); let n = 0; for await (const c of ds.readChunks()) n += c.layers.reduce((s, l) => s + l.featureCount, 0);
      ds.close(); counts.push(n);
    }
    return counts;
  });
  expect(result).toEqual([4, 4, 4]);
});
for (const mode of ['changed', 'badrange', 'noetag', 'badcrc']) {
  test(`reject ${mode}`, async ({ page }) => {
    const message = await page.evaluate(async mode => {
      const { TopoBufDataset } = await import('/packages/topobuf-js/dist/index.js'); let ds;
      try { ds = await TopoBufDataset.open(`/examples/browser-demo/data/zstd.topobuf?mode=${mode}&test=${Math.random()}`); await ds.readChunk(0); return 'ACCEPTED'; }
      catch (e) { return String(e); } finally { ds?.close(); }
    }, mode);
    expect(message).not.toBe('ACCEPTED');
    expect(message).toMatch(/ETag|Range|CRC32C|HTTP/i);
  });
}
test('bounded HTTP 200 fallback and explicit immutable-URL opt-in', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { TopoBufDataset } = await import('/packages/topobuf-js/dist/index.js');
    const url = '/examples/browser-demo/data/zstd.topobuf';
    const a = await TopoBufDataset.open(url + '?mode=norange'); const n = a.entries().length; a.close();
    let over = false; try { await TopoBufDataset.open(url + '?mode=norange', { source: { maxFullDownloadBytes: 40 } }); } catch { over = true; }
    const b = await TopoBufDataset.open(url + '?mode=noetag', { source: { allowUnvalidatedRanges: true } }); const c = await b.readChunk(0); b.close();
    return { n, over, ok: c.layers.length };
  });
  expect(result).toEqual({ n: 3, over: true, ok: 1 });
});
test('abort, close, malformed bytes and decoded budget', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { TopoBufDataset } = await import('/packages/topobuf-js/dist/index.js');
    const ds = await TopoBufDataset.open('/examples/browser-demo/data/zstd.topobuf?delay=500');
    const controller = new AbortController(); const job = ds.readChunk(0, { signal: controller.signal }).catch(e => e.name);
    setTimeout(() => controller.abort(), 20); const aborted = await job;
    ds.close(); let closed = false; try { await ds.readChunk(0); } catch { closed = true; }
    const bytes = new Uint8Array(await (await fetch('/examples/browser-demo/data/none.topobuf')).arrayBuffer());
    bytes[12] ^= 1; let crc = false; try { await TopoBufDataset.open(bytes); } catch (e) { crc = String(e).includes('CRC'); }
    let budget = false;
    const tiny = await TopoBufDataset.open('/examples/browser-demo/data/none.topobuf', { limits: { maxCoordinates: 1 } });
    try { await tiny.readChunk(0); } catch { budget = true; } finally { tiny.close(); }
    return { aborted, closed, crc, budget };
  });
  expect(result).toEqual({ aborted: 'AbortError', closed: true, crc: true, budget: true });
});
test('Worker transfer, backpressure, cancellation and recovery', async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { TopoBufWorkerPool } = await import('/packages/topobuf-worker/dist/index.js');
    const file = new Uint8Array(await (await fetch('/examples/browser-demo/data/zstd.topobuf')).arrayBuffer());
    const dv = new DataView(file.buffer); const n = dv.getUint32(8, true); const tail = file.slice(-24); const tv = new DataView(tail.buffer);
    const indexOffset = Number(tv.getBigUint64(4, true));
    const catalog = { prefix: file.slice(0, n + 16), footer: tail, index: file.slice(indexOffset, -24), fileSize: BigInt(file.length) };
    const { TopoBufDataset } = await import('/packages/topobuf-js/dist/index.js');
    const ds = await TopoBufDataset.open(file); const entries = ds.entries(); ds.close();
    const frames = entries.map(e => file.slice(Number(e.offset), Number(e.offset + e.length)));
    const pool = new TopoBufWorkerPool({ size: 1, maxQueuedJobs: 1, workerFactory: () => new Worker('/out/browser-audit/entry.js', { type: 'module' }) });
    const session = await pool.open(catalog, {});
    const aborter = new AbortController();
    const running = session.decodeChunk(0, frames[0], aborter.signal).catch(e => e.name);
    const queued = session.decodeChunk(1, frames[1]);
    const overflow = await session.decodeChunk(2, frames[2]).then(() => false, () => true);
    aborter.abort(); const aborted = await running;
    const empty = await queued;
    const c = await session.decodeChunk(0, frames[0]);
    const bits = [...new BigUint64Array(c.layers[0].geometry.coordinates.buffer)].map(n => n.toString(16).padStart(16, '0'));
    const expected = await (await fetch('/examples/browser-demo/data/expected.json')).json();
    const types = c.layers[0].geometry.coordinates instanceof Float64Array && typeof c.layers[0].ids.values[0] === 'bigint';
    pool.close(); return { overflow, aborted, empty: empty.layers[0].geometry.coordinates.length, bits, expected: expected.points, types };
  });
  expect(result.overflow).toBe(true); expect(result.aborted).toBe('AbortError'); expect(result.empty).toBe(0);
  expect(result.bits).toEqual(result.expected); expect(result.types).toBe(true);
});
