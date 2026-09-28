/** Checked wire-0.2 columns. All TypedArrays own their buffers. */
export interface Bounds { readonly min: readonly number[]; readonly max: readonly number[] }
export type GeometryType = 1 | 2 | 3 | 4 | 5 | 6;
export interface PropertySchema { readonly name: string; readonly type: number }
export interface LayerSchema {
  readonly id: number; readonly name: string; readonly geometryType: GeometryType;
  readonly featureCount: bigint; readonly idType: number;
  readonly properties: readonly PropertySchema[];
}
export interface SpatialReference {
  readonly epsg: number | null; readonly wkt: string;
  readonly sourceSrid: number | null; readonly authority: string; readonly authorityCode: string;
}
export interface Metadata {
  readonly name: string; readonly dimensions: 2 | 3; readonly coordinateEncoding: 1;
  readonly crs: SpatialReference | null; readonly bbox: Bounds | null;
  readonly metadata: Readonly<Record<string, string>>; readonly layers: readonly LayerSchema[];
}
export interface ChunkEntry {
  /** Index position is not necessarily the wire chunk ID. */
  readonly position: number; readonly id: number;
  readonly offset: bigint; readonly length: bigint;
  readonly bbox: Bounds | null; readonly featureCount: number;
}
export type ColumnValues = Uint8Array | Int32Array | Uint32Array | BigInt64Array | BigUint64Array | Float32Array | Float64Array;
export interface PropertyColumnView {
  readonly name: string; readonly type: number;
  readonly validity: Uint8Array; readonly presence: Uint8Array; readonly values: ColumnValues;
}
export interface IdColumnView {
  readonly type: 0 | 1 | 2 | 3; readonly validity: Uint8Array;
  readonly values: BigUint64Array | BigInt64Array | Uint32Array | null;
}
export interface GeometryBuffers {
  readonly offsets: Uint32Array; readonly partOffsets: Uint32Array;
  readonly polygonOffsets: Uint32Array; readonly ringOffsets: Uint32Array;
  readonly arcRefs: Uint32Array;
  /** Point coordinates. Lines/polygons reference ChunkView.arcs. */
  readonly coordinates: Float64Array;
}
export interface LayerView {
  readonly id: number; readonly name: string; readonly geometryType: GeometryType;
  readonly featureCount: number; readonly rowStart: bigint; readonly bbox: Bounds | null;
  readonly validity: Uint8Array; readonly ids: IdColumnView;
  readonly geometry: GeometryBuffers; readonly columns: readonly PropertyColumnView[];
}
export interface ChunkView {
  readonly id: number; readonly dimensions: 2 | 3; readonly bbox: Bounds | null;
  readonly strings: readonly string[];
  readonly arcs: { readonly offsets: Uint32Array; readonly coordinates: Float64Array };
  readonly layers: readonly LayerView[];
}
export interface DecodeLimits {
  maxChunkBytes?: number; maxDecodedBytes?: number; maxFeatures?: number;
  maxArcs?: number; maxCoordinates?: number; maxExpandedCoordinates?: number;
  maxStrings?: number; maxChunks?: number; maxLayers?: number; maxProperties?: number;
}
export interface CatalogBytes {
  readonly prefix: Uint8Array; readonly footer: Uint8Array;
  readonly index: Uint8Array; readonly fileSize: bigint;
}
export interface DecoderSession {
  decodeChunk(position: number, frame: Uint8Array, signal?: AbortSignal): Promise<ChunkView>;
  close(): void;
}
export interface DecoderBackend {
  open(catalog: CatalogBytes, limits: DecodeLimits, signal?: AbortSignal): Promise<DecoderSession>;
}
export type BBox = readonly [number, number, number, number];
