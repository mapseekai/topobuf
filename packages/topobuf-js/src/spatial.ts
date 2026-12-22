import type { BBox, ChunkEntry } from './types.js';

const fanout = 16;

// Each parent covers 16 consecutive nodes. Leaves are the original entries,
// so depth-first traversal returns file positions in order, even with null boxes.
export class PackedTree {
  private readonly levels: Float64Array[] = [];

  constructor(private readonly entries: readonly ChunkEntry[]) {
    let count = entries.length;
    while (count > fanout) {
      const children = this.levels.at(-1);
      const parents = new Float64Array(Math.ceil(count / fanout) * 4);
      for (let i = 0; i < count; i++) {
        const p = Math.floor(i / fanout) * 4;
        if (i % fanout === 0) parents.set([Infinity, Infinity, -Infinity, -Infinity], p);
        const b = children ? null : entries[i]!.bbox;
        if (!children && !b) continue;
        const j = i * 4;
        parents[p] = Math.min(parents[p]!, b ? b.min[0]! : children![j]!);
        parents[p + 1] = Math.min(parents[p + 1]!, b ? b.min[1]! : children![j + 1]!);
        parents[p + 2] = Math.max(parents[p + 2]!, b ? b.max[0]! : children![j + 2]!);
        parents[p + 3] = Math.max(parents[p + 3]!, b ? b.max[1]! : children![j + 3]!);
      }
      this.levels.push(parents);
      count = parents.length / 4;
    }
  }

  query([x0, y0, x1, y1]: BBox): ChunkEntry[] {
    const hits: ChunkEntry[] = [];
    const visit = (level: number, start: number) => {
      const nodes = this.levels[level];
      if (!nodes) {
        const end = Math.min(start + fanout, this.entries.length);
        for (let i = start; i < end; i++) {
          const entry = this.entries[i]!;
          const b = entry.bbox;
          if (b && b.min[0]! <= x1 && b.max[0]! >= x0 && b.min[1]! <= y1 && b.max[1]! >= y0) hits.push(entry);
        }
        return;
      }
      const end = Math.min(start + fanout, nodes.length / 4);
      for (let i = start; i < end; i++) {
        const j = i * 4;
        if (nodes[j]! <= x1 && nodes[j + 2]! >= x0 && nodes[j + 1]! <= y1 && nodes[j + 3]! >= y0) {
          visit(level - 1, i * fanout);
        }
      }
    };
    visit(this.levels.length - 1, 0);
    return hits;
  }
}
