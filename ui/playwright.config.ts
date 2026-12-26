import { defineConfig, devices } from '@playwright/test';

/** Chromium on each pull request; the three engines each night (MG-REQ-1438.2). */
const every = process.env['MERGUS_UI_BROWSERS'] === 'all';
const port = 4179;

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
  webServer: {
    command: `npx vite preview --host 127.0.0.1 --port ${port} --strictPort`,
    url: `http://127.0.0.1:${port}/`,
  },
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
