import { expect, type Page, test } from '@playwright/test';
import { type Change, NOW, openApp, section } from './page';

/** What the owner sees before the merge (MG-REQ-1464): each state of the frame has a picture. */
interface Screen {
  readonly hash?: string;
  readonly change?: Change;
  /** Leaves the page as the picture has it. */
  readonly show: (page: Page) => Promise<unknown>;
}

const SCREENS: Readonly<Record<string, Screen>> = {
  home: { show: (page) => section(page, 'home') },
  runs: {
    hash: '#/runs',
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
  out: {
    change: { session: true },
    show: (page) => page.getByText('This page needs a new address').waitFor(),
  },
};

for (const theme of ['light', 'dark'] as const) {
  for (const width of [1440, 390]) {
    test(`mg_req_1464_owner_sees_the_frame states_and_pictures ${theme} ${width}`, async ({
      page,
      browserName,
    }) => {
      test.skip(browserName !== 'chromium', 'the pictures are those of Chromium');
      await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.clock.setFixedTime(NOW);
      for (const [name, { hash = '', change = {}, show }] of Object.entries(SCREENS)) {
        await openApp(page, hash, { theme }, { now: NOW, ...change });
        await show(page);
        await expect.soft(page).toHaveScreenshot(`frame-${name}-${theme}-${width}.png`);
        await page.context().clearCookies();
        await page.goto('about:blank');
      }
    });
  }
}
