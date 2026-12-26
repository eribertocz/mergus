import { expect, type Page, test } from '@playwright/test';
import { type Change, NOW, openApp, section } from './page';

/** What the owner sees before the merge (MG-REQ-1464): each state of the frame has a picture. */
interface Screen {
  /** The only width that has it. */
  readonly width?: number;
  readonly language?: 'es';
  readonly hash?: string;
  readonly change?: Change;
  /** Leaves the page as the picture has it. */
  readonly show: (page: Page) => Promise<unknown>;
}

const SCREENS: Readonly<Record<string, Screen>> = {
  home: { show: (page) => section(page, 'home') },
  // The one with a choice of environment: a project with one does not show it.
  runs: {
    hash: '#/runs',
    change: { many: true },
    show: async (page) => (await section(page, 'runs')).getByRole('row').nth(3).waitFor(),
  },
  error: {
    hash: '#/runs',
    change: { fails: '/runs' },
    show: async (page) => (await section(page, 'runs')).getByRole('alert').waitFor(),
  },
  empty: {
    hash: '#/runs',
    change: { empty: '/runs' },
    show: async (page) => (await section(page, 'runs')).getByText('Nothing here yet').waitFor(),
  },
  search: {
    show: async (page) => {
      await section(page, 'home');
      await page.keyboard.press('Control+k');
      const field = page.getByRole('combobox', { name: 'Search' });
      await expect(field).toBeFocused();
      await field.fill('oders');
      await expect(page.locator('mg-search li')).toHaveCount(20);
    },
  },
  question: {
    hash: '#/runs',
    show: async (page) => {
      await (await section(page, 'runs')).getByRole('button', { name: 'Run now' }).click();
      await page.getByRole('dialog', { name: 'Run every table now?' }).waitFor();
    },
  },
  look: {
    show: async (page) => {
      await section(page, 'home');
      const more = page.getByRole('button', { name: 'More' });
      if (await more.isVisible()) await more.click();
      await page.getByRole('button', { name: 'Look' }).click();
      await page.getByRole('dialog', { name: 'Look' }).waitFor();
    },
  },
  opening: {
    change: { slow: 9000 },
    show: async (page) => {
      await page.getByText('Opening your project\u2026').waitFor();
      // Its last image: the logo takes 3.4 seconds to form.
      await page.waitForTimeout(4000);
    },
  },
  more: {
    width: 390,
    show: async (page) => {
      await section(page, 'home');
      await page.getByRole('button', { name: 'More' }).click();
      await page.getByRole('button', { name: 'Look' }).waitFor();
    },
  },
  spanish: {
    hash: '#/runs',
    language: 'es',
    show: async (page) => (await section(page, 'runs')).getByRole('row').nth(3).waitFor(),
  },
  out: {
    change: { session: true },
    show: (page) => page.getByText('This page needs a new address').waitFor(),
  },
};

for (const theme of ['light', 'dark'] as const) {
  for (const width of [1440, 390]) {
    test(`mg_req_1464_owner_sees_the_frame states_and_pictures ${theme} ${width}`, async ({
      browser,
      browserName,
    }) => {
      test.skip(browserName !== 'chromium', 'the pictures are those of Chromium');
      for (const [name, screen] of Object.entries(SCREENS)) {
        const { hash = '', change = {}, language, show } = screen;
        if (screen.width !== undefined && screen.width !== width) continue;
        // Each one is of a person who comes for the first time.
        const context = await browser.newContext({
          viewport: { width, height: width === 390 ? 844 : 900 },
          reducedMotion: 'reduce',
        });
        const page = await context.newPage();
        await page.clock.setFixedTime(NOW);
        await openApp(
          page,
          hash,
          { theme, ...(language && { language }) },
          { now: NOW, many: false, ...change },
        );
        await show(page);
        await expect.soft(page).toHaveScreenshot(`frame-${name}-${theme}-${width}.png`);
        await context.close();
      }
    });
  }
}
