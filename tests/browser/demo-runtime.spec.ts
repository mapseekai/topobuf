import { test, expect } from '@playwright/test';
for (const backend of ['direct', 'worker']) {
  test(`demo loads URL with ${backend}`, async ({ page }) => {
    const errors: string[] = []; page.on('pageerror', e => errors.push(e.message));
    await page.goto('/examples/browser-demo/index.html');
    await page.locator('#backend').selectOption(backend);
    await page.locator('#url').fill('/data/zstd.topobuf');
    await page.locator('#open').click();
    await expect(page.locator('#status')).toContainText('完成：');
    await expect(page.locator('#metadata')).toContainText('coordinateEncoding');
    expect(await page.locator('#layers option').count()).toBeGreaterThan(0);
    expect(errors).toEqual([]);
  });
}
test('demo built-in sample loads', async ({ page }) => {
  await page.goto('/examples/browser-demo/index.html');
  await page.locator('#sample').click();
  await expect(page.locator('#status')).toContainText('完成：');
  await expect(page.locator('#status')).not.toHaveClass('error');
});
