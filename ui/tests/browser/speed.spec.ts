import { expect, type Page, test } from '@playwright/test';
import { THEMES } from '../../src/tokens/tokens';
import { openApp, section, violations } from './page';

test('mg_req_1426_ui_performance_and_accessibility: the first load takes under a second', async ({
  page,
}) => {
  await openApp(page);
  const home = await section(page, 'home');
  await expect(home.getByText('The orders of today did not load')).toBeVisible();
  // From the first byte asked to the data of the first section on the page.
  await page.goto('about:blank');
  const from = Date.now();
  await page.goto('/');
  await (await section(page, 'home')).getByText('The orders of today did not load').waitFor();
  expect(Date.now() - from).toBeLessThan(1000);
});

/** The longest time from what a person does until the page shows it, as the browser counts it. */
const slowest = (page: Page): Promise<number> =>
  page.evaluate(
    () =>
      new Promise<number>((told) => {
        const { times } = window as unknown as { times: number[] };
        // An event is told some frames after its paint.
        setTimeout(() => {
          told(Math.max(0, ...times));
        }, 300);
      }),
  );

test('mg_req_1426_ui_performance_and_accessibility: what a person does shows within 100 ms', async ({
  page,
  browserName,
}) => {
  test.skip(browserName !== 'chromium', 'only Chromium tells the time of every interaction');
  await page.addInitScript(() => {
    const times: number[] = [];
    Object.assign(window, { times });
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) times.push(entry.duration);
    }).observe({ type: 'event', buffered: true, durationThreshold: 16 } as never);
  });
  await openApp(page);
  await section(page, 'home');
  for (const name of ['Runs', 'Flow', 'Models', 'Home']) {
    await page.getByRole('navigation').getByRole('link', { name }).click();
    await section(page, name.toLowerCase());
  }
  await page.keyboard.press('Control+k');
  await page.keyboard.type('orders_clean', { delay: 30 });
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Escape');
  expect(await slowest(page)).toBeLessThan(100);
});

test('mg_req_1426_ui_performance_and_accessibility: the frame is used with the keyboard alone', async ({
  page,
}) => {
  await openApp(page, '', {}, { incidents: 0 });
  await section(page, 'home');
  const focused = (): Promise<string> =>
    page.evaluate(() => {
      let at = document.activeElement;
      while (at?.shadowRoot?.activeElement != null) at = at.shadowRoot.activeElement;
      return at?.tagName === 'IFRAME' ? 'the piece' : (at?.textContent.trim() ?? '');
    });
  const reached: string[] = [];
  for (let press = 0; press < 30 && reached.at(-1) !== 'the piece'; press += 1) {
    await page.keyboard.press('Tab');
    reached.push(await focused());
  }
  // The order of the page is the order in which it is read.
  expect(reached.map((name) => name.replace(/\s*Ctrl K/, ''))).toEqual([
    'Search',
    ...['Home', 'Flow', 'Stored data', 'Runs', 'Incidents', 'Connections', 'Models', 'Settings'],
    'Look',
    'the piece',
  ]);
  // Out of the piece again, back to the navigation, and to another section.
  await page.keyboard.press('Shift+Tab');
  for (let press = 0; press < 5 && (await focused()) !== 'Look'; press += 1) {
    await page.keyboard.press('Shift+Tab');
  }
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog', { name: 'Look' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog', { name: 'Look' })).toBeHidden();
  expect(await focused()).toBe('Look');
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Runs');
  await page.keyboard.press('Enter');
  await section(page, 'runs');
  expect(await focused()).toBe('the piece');
});

for (const theme of THEMES) {
  for (const language of ['en', 'es'] as const) {
    test(`mg_req_1426_ui_performance_and_accessibility: WCAG 2.2 AA ${theme} ${language}`, async ({
      page,
    }) => {
      await openApp(page, '#/runs', { theme, language });
      const runs = await section(page, 'runs');
      await expect(runs.getByRole('row')).toHaveCount(4);
      expect(await violations(page)).toEqual([]);
      await page.keyboard.press('Control+k');
      await expect(page.getByRole('combobox')).toBeFocused();
      await page.getByRole('combobox').fill('orders');
      await expect(page.locator('mg-search li')).toHaveCount(20);
      expect(await violations(page)).toEqual([]);
    });
  }
}

test('mg_req_1426_ui_performance_and_accessibility: WCAG 2.2 AA on a phone, and what is over the page', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openApp(page, '#/settings');
  const settings = await section(page, 'settings');
  expect(await violations(page)).toEqual([]);
  await page.getByRole('button', { name: 'More' }).click();
  expect(await violations(page)).toEqual([]);
  await page.getByRole('button', { name: 'Look' }).click();
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press('Escape');
  await settings.getByLabel('Name of the table').fill('orders');
  await page.getByRole('button', { name: 'More' }).click();
  await page.getByRole('navigation').getByRole('link', { name: 'Stored data' }).click();
  await expect(page.locator('mg-dialog#question dialog')).toBeVisible();
  expect(await violations(page)).toEqual([]);
  // Nothing is wider than the phone.
  const wide = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(wide).toBe(390);
});
