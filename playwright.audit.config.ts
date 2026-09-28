import { defineConfig, devices } from '@playwright/test';
export default defineConfig({
  testDir: './tests/browser-contract', fullyParallel: true, workers: 3, timeout: 30000,
  outputDir: 'test-results-audit',
  reporter: [['list'], ['json', { outputFile: 'out/browser-contract-tests.json' }]],
  use: { baseURL: 'http://127.0.0.1:4179' },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'firefox', use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
  webServer: { command: 'node scripts/browser_server.mjs', env: { PORT: '4179' }, url: 'http://127.0.0.1:4179/tests/browser-contract/audit.html', reuseExistingServer: false },
});
