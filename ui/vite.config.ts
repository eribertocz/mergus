import { defineConfig } from 'vitest/config';
import { checks } from './scripts/checks.ts';
import { actions, host } from './scripts/plugins.ts';

/** What every build of the UI has. `scripts/build.ts` says what each one makes. */
export default defineConfig({
  base: './',
  plugins: [host(), checks(), actions([])],
  build: {
    // The last two versions of each supported browser (MG-REQ-1438.5).
    target: ['chrome140', 'edge140', 'firefox143', 'safari26'],
    // The policy of the pages forbids `data:` addresses.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
  },
  server: { fs: { allow: ['..'] } },
  test: {
    include: ['tests/unit/**/*.test.ts'],
    reporters: ['default', 'json'],
    outputFile: 'reports/unit.json',
  },
});
