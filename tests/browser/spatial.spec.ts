import { expect, test } from '@playwright/test';
import { PackedTree } from '../../packages/topobuf-js/src/spatial';

test('packed bounds match a linear scan in file order, including empty groups', () => {
  const entries = Array.from({ length: 531 }, (_, i) => ({
    id: 1000 - i, position: i, offset: BigInt(i * 32), length: 32n, featureCount: 1,
    bbox: i < 32 ? null : { min: [i, -i], max: [i + 2, 1] },
  }));
  for (const size of [0, 1, 16, 17, 256, 257, 531]) {
    const part = entries.slice(0, size);
    const tree = new PackedTree(part);
    for (const x of [-1, 31, 34, 252, 256, 510, 532, 533]) {
      const expected = part.filter(e => e.bbox && e.bbox.min[0]! <= x + 4 && e.bbox.max[0]! >= x);
      expect(tree.query([x, 0, x + 4, 1])).toEqual(expected);
      expect(tree.query([x, 2, x + 4, 3])).toEqual([]);
    }
  }
});
