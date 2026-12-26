import { expect, type Locator, test } from '@playwright/test';
import { open } from './page';

const box = async (found: Locator) => {
  const area = await found.boundingBox();
  if (area === null) throw new Error('it is not drawn');
  return { ...area, right: area.x + area.width, bottom: area.y + area.height };
};

test.describe('on a phone', () => {
  test.use({ viewport: { width: 390, height: 844 } });

  test('mg_req_1455_a_table_on_a_phone_shows_the_state', async ({ page }) => {
    await open(page, { density: 'compact' });
    const table = page.locator('mg-table').first();
    const view = table.locator('.view');
    expect(await view.evaluate((at) => at.scrollWidth - at.clientWidth)).toBe(0);
    const row = table.getByRole('row').nth(5);
    const state = await box(row.locator('mg-status'));
    expect(state.right).toBeLessThanOrEqual((await box(view)).right);
    await expect(row.getByRole('cell')).toHaveCount(2);
    await expect(row.getByRole('cell').first()).toContainText(/Amount [\d,.]+/);
    // The rows take the height of the phone, and none is over the next one.
    const next = await box(table.getByRole('row').nth(6));
    expect(next.y).toBeGreaterThanOrEqual((await box(row)).bottom);
  });

  test('mg_req_1455_a_toast_on_a_phone_is_wide_and_over_the_bar', async ({ page }) => {
    await page.emulateMedia({ reducedMotion: 'reduce' });
    await open(page);
    const bar = await box(page.locator('mg-navigation nav').first());
    await page.locator('#open-toast').click();
    const toast = await box(page.locator('#toast .over'));
    expect([toast.x, toast.right]).toEqual([16, 374]);
    expect(844 - toast.bottom).toBeGreaterThanOrEqual(bar.height);
  });
});

test('mg_req_1455_rows_follow_a_change_of_height', async ({ page }) => {
  await open(page, { density: 'compact' });
  const rows = page.locator('mg-table').first().getByRole('row');
  const step = async () => (await box(rows.nth(3))).y - (await box(rows.nth(2))).y;
  expect(await step()).toBe(32);
  await page.setViewportSize({ width: 390, height: 844 });
  // On a phone a row is as high as its lines, and the next one starts where it ends.
  await expect.poll(step).toBeGreaterThan(44);
  const [row, next] = [await box(rows.nth(2)), await box(rows.nth(3))];
  expect(next.y).toBeCloseTo(row.bottom, 0);
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect.poll(step).toBe(32);
});

test('mg_req_1455_neighbors_leave_room_for_their_rings', async ({ page }) => {
  await open(page);
  const near = await page.locator('mg-catalog').evaluate((catalog) => {
    const groups = [...(catalog.shadowRoot?.querySelectorAll('.row, .stack') ?? [])];
    return groups.flatMap((group) => {
      const areas = [...group.children].map((child) => child.getBoundingClientRect());
      return areas.slice(1).map((area, index) => {
        const before = areas[index] ?? area;
        return Math.max(area.left - before.right, area.top - before.bottom);
      });
    });
  });
  expect(near.length).toBeGreaterThan(20);
  expect(Math.min(...near)).toBeGreaterThanOrEqual(8);
  await page.locator('#open-dialog').click();
  const actions = page.locator('#dialog mg-button[slot="actions"]');
  const gap = (await box(actions.nth(1))).x - (await box(actions.nth(0))).right;
  expect(gap).toBeGreaterThanOrEqual(8);
});

test('mg_req_1455_the_cross_is_on_the_line_of_the_title', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page);
  for (const name of ['dialog', 'side']) {
    await page.locator(`#open-${name}`).click();
    const title = await box(page.locator(`#${name} h2`));
    const cross = await box(page.locator(`#${name} header mg-button`));
    const middle = (area: { y: number; height: number }) => area.y + area.height / 2;
    expect(Math.abs(middle(title) - middle(cross)), name).toBeLessThanOrEqual(1);
    await page.keyboard.press('Escape');
  }
});

test.describe('with a finger', () => {
  test.use({ hasTouch: true });

  test('mg_req_1455_what_a_finger_presses_is_44_pixels_high', async ({ page }) => {
    await open(page, { density: 'compact' });
    const coarse = await page.evaluate(() => matchMedia('(pointer: coarse)').matches);
    test.skip(!coarse, 'this engine does not imitate a finger');
    await page.locator('#menu mg-button').click();
    const low = await page.locator('mg-catalog').evaluate((catalog) => {
      const found: string[] = [];
      const pressed = 'button, input:not([type="checkbox"]), select, a, label:has(input), .row';
      const walk = (root: ParentNode, owner: string): void => {
        for (const element of root.querySelectorAll<HTMLElement>('*')) {
          if (element.shadowRoot !== null) walk(element.shadowRoot, element.localName);
          // Its place in the page: a pressed control is drawn smaller for a moment.
          const height = element.offsetHeight;
          if (!element.matches(pressed) || owner === 'mg-catalog' || height === 0) continue;
          if (height < 44) found.push(`${owner} ${element.localName}`);
        }
      };
      if (catalog.shadowRoot !== null) walk(catalog.shadowRoot, 'mg-catalog');
      return found;
    });
    expect(low).toEqual([]);
  });
});

test('mg_req_1455_the_icon_of_an_error_is_on_its_first_line', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  const note = page.locator('mg-field[error]:not([error=""])').locator('.error');
  const words = await box(note.locator('> span'));
  const icon = await box(note.locator('mg-icon'));
  expect(words.height).toBeGreaterThan(icon.height * 1.5);
  expect(Math.abs(icon.y - words.y)).toBeLessThanOrEqual(2);
});
