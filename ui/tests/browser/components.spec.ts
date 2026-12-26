import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

import { THEMES } from '../../src/tokens/tokens';
import { open } from './page';

const COMPONENTS = [
  'button',
  'field',
  'select',
  'checkbox',
  'tabs',
  'status',
  'notice',
  'empty',
  'progress',
  'panel',
  'table',
  'tree',
  'code',
  'page-header',
  'over',
  'navigation',
  'logo',
];
/** What opens over the page, by the button that opens it: each has a picture of the window. */
const OVER = {
  dialog: '#open-dialog',
  side: '#open-side',
  toast: '#open-toast',
  menu: '#menu mg-button',
};
const WIDTHS = [1440, 390];

test('the catalog has the pictures of every component', async ({ page }) => {
  await open(page);
  const shown = await page
    .locator('mg-catalog [data-picture]')
    .evaluateAll((panels) => panels.map((panel) => panel.getAttribute('data-picture')));
  expect(shown.toSorted()).toEqual(COMPONENTS.toSorted());
});

for (const theme of ['light', 'dark'] as const) {
  for (const width of WIDTHS) {
    test(`mg_req_1455_components_states_and_pictures ${theme} ${width}`, async ({
      page,
      browserName,
    }) => {
      // One engine draws the approved pictures; the others run every other test.
      test.skip(browserName !== 'chromium', 'the pictures are those of Chromium');
      await page.setViewportSize({ width, height: 900 });
      await page.emulateMedia({ reducedMotion: 'reduce' });
      await open(page, { theme });
      for (const name of COMPONENTS) {
        await expect
          .soft(page.locator(`[data-picture="${name}"]`))
          .toHaveScreenshot(`${name}-${theme}-${width}.png`);
      }
      for (const [name, opener] of Object.entries(OVER)) {
        await page.locator(opener).click();
        await expect.soft(page).toHaveScreenshot(`open-${name}-${theme}-${width}.png`);
        if (name === 'toast') await page.locator('#toast mg-button').click();
        else await page.keyboard.press('Escape');
      }
    });
  }
}

for (const theme of ['high-contrast-light', 'high-contrast-dark'] as const) {
  test(`mg_req_1455_components_states_and_pictures ${theme}`, async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'the pictures are those of Chromium');
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await open(page, { theme });
    await expect(page).toHaveScreenshot(`catalog-${theme}-1440.png`, { fullPage: true });
  });
}

for (const theme of THEMES) {
  for (const language of ['en', 'es'] as const) {
    test(`mg_req_1455_components_meet_aa ${theme} ${language}`, async ({ page }) => {
      await open(page, { theme, language });
      const found = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
        .analyze();
      const told = found.violations.map(
        ({ id, nodes }) => `${id}: ${nodes.map((node) => node.html).join(' ')}`,
      );
      expect(told).toEqual([]);
    });
  }
}

test('mg_req_1455_everything_is_reached_with_the_keyboard', async ({ page }) => {
  await open(page);
  const focused = () =>
    page.evaluate(() => {
      let at = document.activeElement;
      const path: string[] = [];
      while (at !== null) {
        path.push(at.id === '' ? at.localName : `${at.localName}#${at.id}`);
        at = at.shadowRoot?.activeElement ?? null;
      }
      return path.join(' ');
    });
  const reach = async (id: string): Promise<void> => {
    for (let press = 0; press < 200; press += 1) {
      if ((await focused()).includes(id)) return;
      await page.keyboard.press('Tab');
    }
    throw new Error(`Tab never reaches ${id}`);
  };
  await reach('mg-table');
  await reach('mg-tree');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('ArrowLeft');
  await expect(page.locator('mg-tree li').first()).toHaveAttribute('aria-expanded', 'false');

  await reach('open-dialog');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toBeHidden();
  expect(await focused()).toContain('open-dialog');

  await reach('mg-menu');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menuitem').first()).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menu')).toBeHidden();
  expect(await focused()).toContain('mg-menu');
});

test('mg_req_1455_nothing_moves_when_data_arrives', async ({ page }) => {
  await open(page);
  const height = (busy: boolean) =>
    page.evaluate(async (waits) => {
      const panel = document.createElement('mg-panel') as HTMLElement & {
        busy: boolean;
        lines: number;
        updateComplete: Promise<unknown>;
      };
      panel.busy = waits;
      panel.lines = 4;
      const row = document.createElement('div');
      row.style.height = 'calc(4 * var(--mg-row))';
      panel.append(row);
      document.body.append(panel);
      await panel.updateComplete;
      await new Promise(requestAnimationFrame);
      const { height } = panel.getBoundingClientRect();
      panel.remove();
      return height;
    }, busy);
  expect(await height(true)).toBe(await height(false));
});

test('mg_req_1455_an_action_answers_in_100_ms', async ({ page }) => {
  await open(page);
  const longest = await page.evaluate(async () => {
    const root = document.querySelector('mg-catalog')?.shadowRoot;
    const table = root?.querySelector('mg-table');
    const sort = table?.shadowRoot?.querySelector('button');
    const times: number[] = [];
    for (let press = 0; press < 5; press += 1) {
      const from = performance.now();
      sort?.click();
      await new Promise(requestAnimationFrame);
      await new Promise((done) => setTimeout(done));
      times.push(performance.now() - from);
    }
    return Math.max(...times);
  });
  expect(longest).toBeLessThan(100);
});
