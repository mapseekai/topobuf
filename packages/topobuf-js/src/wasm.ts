import init, { metadata_length, footer_info, WasmDecoder } from '../wasm/topobuf_wasm.js';
import { aborted, check } from './errors.js';
import type { CatalogBytes, ChunkEntry, ChunkView, DecodeLimits, DecoderBackend, DecoderSession, GeometryType, Bounds, Metadata } from './types.js';
let loading: Promise<void> | undefined;
/** Configure before the first open when supplying a custom WASM URL/module. */
export function initTopoBuf(input?: Parameters<typeof init>[0]): Promise<void> {
  return loading ??= init(input).then(() => undefined).catch((e: unknown) => { loading = undefined; throw e; });
}
export async function headerLength(header: Uint8Array, limits: DecodeLimits): Promise<number> {
  await initTopoBuf(); return metadata_length(header, limits);
}
export async function footerInfo(footer: Uint8Array, fileSize: bigint, limits: DecodeLimits): Promise<{ index_offset: bigint; index_length: bigint }> {
  await initTopoBuf(); return footer_info(footer, fileSize, limits) as { index_offset: bigint; index_length: bigint };
}
function freeze<T>(v: T): T {
  if (v && typeof v === 'object' && !Object.isFrozen(v)) {
    Object.freeze(v); for (const x of Object.values(v)) freeze(x);
  }
  return v;
}
/** Objects here are produced only by the validated Rust catalog parser. */
export function catalogInfo(decoder: WasmDecoder): { metadata: Metadata; entries: readonly ChunkEntry[] } {
  const m = decoder.metadata();
  const metadata: Metadata = {
    name: m.name, dimensions: m.dimensions, coordinateEncoding: m.coordinate_encoding,
    crs: m.crs ? { epsg: m.crs.epsg || null, wkt: m.crs.wkt, sourceSrid: m.crs.source_srid,
      authority: m.crs.authority, authorityCode: m.crs.authority_code } : null,
    bbox: m.bbox, metadata: m.metadata,
    layers: m.layers.map((l: { id: number; name: string; geometry_type: GeometryType; feature_count: bigint; id_type: number; properties: Metadata['layers'][number]['properties'] }) => ({
      id: l.id, name: l.name, geometryType: l.geometry_type, featureCount: l.feature_count,
      idType: l.id_type, properties: l.properties,
    })),
  };
  const entries: ChunkEntry[] = decoder.index().map((e: { chunk_id: number; offset: bigint; length: bigint; bbox: Bounds | null; feature_count: number }, position: number) => ({
    position, id: e.chunk_id, offset: e.offset, length: e.length, bbox: e.bbox, featureCount: e.feature_count,
  }));
  return { metadata: freeze(metadata), entries: freeze(entries) };
}
export async function openWasmCatalog(catalog: CatalogBytes, limits: DecodeLimits): Promise<WasmDecoder> {
  await initTopoBuf(); return new WasmDecoder(catalog.prefix, catalog.footer, catalog.index, catalog.fileSize, limits);
}
export class WasmBackend implements DecoderBackend {
  async open(catalog: CatalogBytes, limits: DecodeLimits, signal?: AbortSignal): Promise<DecoderSession> {
    aborted(signal); const decoder = await openWasmCatalog(catalog, limits);
    try { aborted(signal); } catch (e) { decoder.free(); throw e; }
    let closed = false;
    return {
      async decodeChunk(position, frame, signal) {
        aborted(signal); check(!closed, 'CLOSED', 'Decoder is closed');
        return decoder.decode_chunk(position, frame) as ChunkView;
      },
      close() { if (!closed) { closed = true; decoder.free(); } },
    };
  }
}
