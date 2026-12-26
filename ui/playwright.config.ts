import { defineConfig, devices } from '@playwright/test';

/** Chromium on each pull request; the three engines each night (MG-REQ-1438.2). */
const every = process.env['MERGUS_UI_BROWSERS'] === 'all';
/** The server of examples, and the reference host of MG-REQ-1402. */
const port = Number(process.env['MERGUS_UI_PORT'] ?? 4179);
export const reference = Number(process.env['MERGUS_REFERENCE_PORT'] ?? 4180);

export default defineConfig({
  testDir: 'tests/browser',
  outputDir: 'test-results',
  // A test that fails is a defect: none runs again to pass.
  retries: 0,
  forbidOnly: true,
  // One at a time: some tests measure frames and times.
  workers: 1,
  reporter: [['list'], ['json', { outputFile: 'reports/browser.json' }]],
  snapshotPathTemplate: 'tests/browser/pictures/{arg}{ext}',
  expect: { toHaveScreenshot: { maxDiffPixelRatio: 0.01, animations: 'disabled' } },
  use: { baseURL: `http://127.0.0.1:${port}/`, locale: 'en-US', timezoneId: 'UTC' },
  // The two servers read `dist-samples/`, which the script `browser` builds first.
  webServer: [
    { command: 'node tests/server/main.ts', url: `http://127.0.0.1:${port}/` },
    { command: 'node tests/reference-host/main.ts', url: `http://127.0.0.1:${reference}/` },
  ],
  projects: [
    {
      name: 'chromium',
      use: {
        ...devices['Desktop Chrome'],
        launchOptions: { args: ['--font-render-hinting=none', '--disable-lcd-text'] },
      },
    },
    ...(every
      ? [
          { name: 'firefox', use: devices['Desktop Firefox'] },
          { name: 'webkit', use: devices['Desktop Safari'] },
        ]
      : []),
  ],
});
