import { defineConfig, devices } from '@playwright/test';
const baseURL = `http://127.0.0.1:${process.env.TOPOBUF_BROWSER_PORT ?? 5198}`;
export default defineConfig({
  testDir: './tests/browser', timeout: 45000, expect: { timeout: 10000 },
  fullyParallel: false, workers: 1, reporter: [['list'], ['json', { outputFile: 'out/browser-report.json' }]],
  use: { baseURL, headless: true },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'firefox', use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
  webServer: { command: 'pnpm demo', url: `${baseURL}/tests/browser/`, reuseExistingServer: false, timeout: 60000 },
});
