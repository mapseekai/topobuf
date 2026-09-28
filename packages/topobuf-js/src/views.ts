import type { ChunkView, IdColumnView, PropertyColumnView } from './types.js';
import { check, integer } from './errors.js';
export function isValid(bitmap: Uint8Array, row: number): boolean {
  check(Number.isSafeInteger(row) && row >= 0, 'ROW', 'Invalid row');
  check(bitmap.byteLength === 0 || row < bitmap.byteLength * 8, 'ROW', 'Bitmap index outside range');
  return bitmap.byteLength === 0 || (bitmap[row >>> 3]! & (1 << (row & 7))) !== 0;
}
export function propertyAt(column: PropertyColumnView, row: number, strings: readonly string[]): string | number | bigint | boolean | null | undefined {
  integer(row, 0, column.values.length - 1, 'row');
  if (!isValid(column.presence, row)) return undefined;
  if (!isValid(column.validity, row)) return null;
  const v = column.values[row]!;
  if (column.type === 8) return strings[Number(v)];
  if (column.type === 1) return v !== 0;
  return v;
}
export function idAt(ids: IdColumnView, row: number, strings: readonly string[]): string | bigint | undefined {
  if (ids.type === 0 || !ids.values) return undefined;
  integer(row, 0, ids.values.length - 1, 'row');
  if (!isValid(ids.validity, row)) return undefined;
  const v = ids.values[row]!;
  return ids.type === 2 ? strings[Number(v)] : v as bigint;
}
export function visitArc(chunk: ChunkView, reference: number, visitor: (coordinates: Float64Array, scalarOffset: number) => void, skipFirst = false): void {
  integer(reference, 0, 0xffffffff, 'arc reference');
  const id = reference >>> 1; const a = chunk.arcs; const d = chunk.dimensions;
  check(id + 1 < a.offsets.length, 'ARC', 'Arc reference is outside range');
  const start = a.offsets[id]!; const end = a.offsets[id + 1]!;
  if (reference & 1) {
    for (let i = end - d - (skipFirst ? d : 0); i >= start; i -= d) visitor(a.coordinates, i);
  } else {
    for (let i = start + (skipFirst ? d : 0); i < end; i += d) visitor(a.coordinates, i);
  }
}
export function transferableBuffers(chunk: ChunkView): ArrayBuffer[] {
  const set = new Set<ArrayBuffer>();
  const add = (v: ArrayBufferView | null) => { if (v) { check(v.buffer instanceof ArrayBuffer, 'BUFFER', 'Expected owned ArrayBuffer'); set.add(v.buffer); } };
  add(chunk.arcs.offsets); add(chunk.arcs.coordinates);
  for (const l of chunk.layers) {
    add(l.validity); add(l.ids.validity); add(l.ids.values);
    for (const v of Object.values(l.geometry)) add(v);
    for (const c of l.columns) { add(c.validity); add(c.presence); add(c.values); }
  }
  return [...set];
}
