import { openWasmCatalog, transferableBuffers } from '@topobuf/js';
import type { CatalogBytes, ChunkView, DecodeLimits } from '@topobuf/js';
type Scope = { onmessage: ((event: MessageEvent) => void) | null; postMessage(value: unknown, transfer?: Transferable[]): void };
const scope = globalThis as unknown as Scope;
let decoder: Awaited<ReturnType<typeof openWasmCatalog>> | undefined;
scope.onmessage = async ({ data }) => {
  try {
    if (data.type === 'init') {
      if (decoder) throw new Error('Worker already initialized');
      decoder = await openWasmCatalog(data.catalog as CatalogBytes, data.limits as DecodeLimits);
      scope.postMessage({ type: 'ready' });
    } else if (data.type === 'decode') {
      if (!decoder) throw new Error('Worker is not initialized');
      const chunk = decoder.decode_chunk(data.position, data.frame) as ChunkView;
      scope.postMessage({ type: 'decoded', id: data.id, chunk }, transferableBuffers(chunk));
    } else throw new Error('Unknown worker request');
  } catch (error) {
    scope.postMessage({ type: 'error', id: data.id ?? 0,
      message: error instanceof Error ? error.message : String(error),
      fatal: error instanceof WebAssembly.RuntimeError });
  }
};
