import { expect, test } from '@playwright/test';
import { open } from './page';

test('mg_req_1439_the_person_picks_theme_density_and_language', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto('/catalog.html');
  const root = page.locator('html');
  await expect(root).toHaveAttribute('data-theme', 'dark');
  await page.emulateMedia({ colorScheme: 'light' });
  await expect(root).toHaveAttribute('data-theme', 'light');

  const pick = (name: string, value: string) =>
    page.locator(`[data-preference="${name}"] select`).selectOption(value);
  await pick('theme', 'high-contrast-dark');
  await pick('density', 'compact');
  await pick('language', 'es');
  await page.reload();
  await expect(root).toHaveAttribute('data-theme', 'high-contrast-dark');
  await expect(root).toHaveAttribute('data-density', 'compact');
  await expect(root).toHaveAttribute('lang', 'es');
  await expect(page.locator('mg-page-header h1').first()).toHaveText('Componentes');
});

test('mg_req_1439_the_typefaces_come_from_the_host', async ({ page }) => {
  const asked: string[] = [];
  page.on('request', (request) => asked.push(request.url()));
  await open(page);
  const loaded = await page.evaluate(() =>
    [...document.fonts].filter((face) => face.status === 'loaded').map((face) => face.family),
  );
  const families = new Set(loaded.map((name) => name.replaceAll('"', '')));
  expect(families).toEqual(new Set(['Inter', 'Space Grotesk', 'JetBrains Mono']));
  const outside = asked.filter((url) => !url.startsWith('http://127.0.0.1:'));
  expect(outside).toEqual([]);
});

test('mg_req_1438_the_page_works_under_the_policy_of_the_host', async ({ page }) => {
  const told: string[] = [];
  page.on('console', (message) => {
    if (message.type() === 'error') told.push(message.text());
  });
  page.on('pageerror', (error) => told.push(error.message));
  await open(page);
  for (const id of ['#open-dialog', '#open-side']) {
    await page.locator(id).click();
    await page.keyboard.press('Escape');
  }
  await page.locator('#open-toast').click();
  await page.locator('#menu mg-button').click();
  expect(told).toEqual([]);
});

test('mg_req_1438_an_old_browser_is_told_so', async ({ page }) => {
  await page.addInitScript(() => {
    CSS.supports = () => false;
  });
  await page.goto('/catalog.html');
  await expect(page.getByRole('heading', { name: 'This browser is too old' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'demasiado antiguo' })).toBeVisible();
});

test('mg_req_1438_the_first_content_shows_within_a_second', async ({ page }) => {
  await open(page);
  // The browser tells the time of a paint after it, so what is in the page may not have it yet.
  const time = await page.evaluate(
    () =>
      new Promise<number>((told) => {
        new PerformanceObserver((list) => {
          const paint = list.getEntriesByName('first-contentful-paint')[0];
          if (paint !== undefined) told(paint.startTime);
        }).observe({ type: 'paint', buffered: true });
      }),
  );
  expect(time).toBeLessThan(1000);
});
