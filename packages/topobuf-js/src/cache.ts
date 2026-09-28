import { integer } from './errors.js';
/** Cache compressed frames only; returned bytes never alias the cache. */
export class FrameCache {
  private readonly items = new Map<number, Uint8Array>(); private used = 0;
  constructor(readonly maxBytes: number) { integer(maxBytes, 0, 512 * 1024 * 1024, 'cacheBytes'); }
  get(key: number): Uint8Array | undefined {
    const value = this.items.get(key); if (!value) return undefined;
    this.items.delete(key); this.items.set(key, value); return value.slice();
  }
  put(key: number, bytes: Uint8Array): void {
    const old = this.items.get(key); if (old) { this.used -= old.byteLength; this.items.delete(key); }
    if (bytes.byteLength > this.maxBytes) return;
    while (this.used + bytes.byteLength > this.maxBytes) {
      const first = this.items.entries().next().value!;
      this.items.delete(first[0]); this.used -= first[1].byteLength;
    }
    this.items.set(key, bytes.slice()); this.used += bytes.byteLength;
  }
  clear(): void { this.items.clear(); this.used = 0; }
  get stats(): { bytes: number; entries: number } { return { bytes: this.used, entries: this.items.size }; }
}
