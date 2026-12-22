// Run after pnpm build:ts. Compare repeated queries on the same sorted catalog.
import { performance } from 'node:perf_hooks';
import assert from 'node:assert/strict';
import { PackedTree } from '../packages/topobuf-js/dist/spatial.js';

const entries = Array.from({ length: 65536 }, (_, position) => {
  let x = 0, y = 0;
  for (let bit = 0; bit < 8; bit++) {
    x |= ((position >> (bit * 2)) & 1) << bit;
    y |= ((position >> (bit * 2 + 1)) & 1) << bit;
  }
  return { position, bbox: { min: [x, y], max: [x + 1, y + 1] } };
});
const queries = Array.from({ length: 512 }, (_, i) => {
  const x = (i * 73) % 251, y = (i * 23) % 249;
  return [x, y, x + 4, y + 4];
});
const start = performance.now();
const tree = new PackedTree(entries);
console.log('Build ms', performance.now() - start);
const linear = ([x, y, a, b]) => entries.filter(({ bbox: r }) =>
  r.min[0] <= a && r.max[0] >= x && r.min[1] <= b && r.max[1] >= y);
for (const q of queries) assert.deepEqual(tree.query(q), linear(q));
for (const [name, query] of [['scan', linear], ['tree', q => tree.query(q)]]) {
  const times = [];
  let count = 0;
  for (let i = 0; i < 7; i++) {
    const begin = performance.now();
    for (const q of queries) count += query(q).length;
    times.push(performance.now() - begin);
  }
  console.log(name, 'ms per 512 queries', times.sort((a, b) => a - b)[3], 'total hits', count);
}
