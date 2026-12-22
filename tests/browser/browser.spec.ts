import { test, expect } from '@playwright/test';
test.beforeEach(async ({ page }) => { await page.goto('/tests/browser/'); await page.waitForFunction(() => !!(window as any).topobufTests); });
for (const codec of ['none', 'gzip', 'brotli', 'zstd', 'shuffle-zstd']) for (const worker of [false, true]) {
  test(`${codec}: ${worker ? 'Worker' : 'direct WASM'} bit-exact columns`, async ({ page }) => {
    const r = await page.evaluate(({ codec, worker }) => (window as any).topobufTests.roundtrip(codec, worker), { codec, worker });
    expect(r.exact).toBe(true); expect(r.layers).toBe(7);
  });
}
test('lazy Range, ETag, bbox and isolated LRU cache', async ({ page }) => { expect((await page.evaluate(() => (window as any).topobufTests.lazy())).requests).toBe(5); });
test('ArrayBuffer, Uint8Array, Blob, File and empty XYZ', async ({ page }) => { expect(await page.evaluate(() => (window as any).topobufTests.local())).toBe(true); });
for (const mode of ['change', 'weak', 'missing', 'wrong-range', 'oversized', '416', 'encoded', 'corrupt']) {
  test(`reject ${mode}`, async ({ page }) => { expect(await page.evaluate(mode => (window as any).topobufTests.rejects(mode), mode)).toBeTruthy(); });
}
test('bounded 200 fallback and explicit immutable URL mode', async ({ page }) => { expect(await page.evaluate(() => (window as any).topobufTests.fallback())).toBe(true); });
test('decoder budgets', async ({ page }) => { expect(await page.evaluate(() => (window as any).topobufTests.limits())).toBe(4); });
test('HTTP abort and timeout', async ({ page }) => { expect(await page.evaluate(() => (window as any).topobufTests.cancellation())).toBe(true); });
test('Worker cancellation, restart, queue/byte limits and close', async ({ page }) => { expect(await page.evaluate(() => (window as any).topobufTests.workers())).toBe(true); });
test('HTTP offsets above Number.MAX_SAFE_INTEGER', async ({ page }) => { expect(await page.evaluate(() => (window as any).topobufTests.bigOffsets())).toBe(true); });

test('Canvas demo loads owned columns and draws another layer', async ({ page }) => {
  await page.goto('/examples/browser-demo/'); await page.getByRole('button', { name: '加载样例' }).click();
  await expect(page.locator('#status')).toContainText('完成：');
  await page.locator('#layers').selectOption('4'); await page.getByRole('button', { name: '读取并绘制' }).click();
  await expect(page.locator('#status')).toContainText('完成：');
  await expect(page.locator('#metadata')).toContainText('browser-fixtures');
});

for (const worker of [false, true]) test(`XY WKB fixture bit-exact: worker=${worker}`, async ({ page }) => {
  expect(await page.evaluate(worker => (window as any).topobufTests.xyTest(worker), worker)).toBe(true);
});

for (const worker of [false, true]) test(`two layers share a reversed XYZ arc: worker=${worker}`, async ({ page }) => {
  const layers = await page.evaluate(worker => (window as any).topobufTests.jointTest(worker), worker);
  expect(layers).toHaveLength(2);
  expect(layers[0].refs).toHaveLength(1);
  expect(layers[1].refs).toEqual([layers[0].refs[0] ^ 1]);
  expect(layers[0].bits).toHaveLength(2);
  expect(layers[0].bits[0].slice(1)).toEqual(['8000000000000000', '0000000000000001']);
  expect(layers[1].bits).toEqual([...layers[0].bits].reverse());
});
