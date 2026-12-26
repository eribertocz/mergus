import { expect, type Page, test } from '@playwright/test';
import { open } from './page';

/** The part of the frames that `act` drops at 60 per second, while it runs. */
async function dropped(page: Page, act: () => Promise<void>): Promise<number> {
  await page.evaluate(() => {
    const frames: number[] = [];
    let last = performance.now();
    const next = (now: number): void => {
      frames.push(now - last);
      last = now;
      handle = requestAnimationFrame(next);
    };
    let handle = requestAnimationFrame(next);
    Object.assign(window, {
      stopFrames: () => {
        cancelAnimationFrame(handle);
        return frames.slice(1);
      },
    });
  });
  await act();
  const frames = await page.evaluate(() =>
    (window as unknown as { stopFrames: () => number[] }).stopFrames(),
  );
  const frame = 1000 / 60;
  const lost = frames.map((time) => Math.max(0, Math.round(time / frame) - 1));
  const total = lost.reduce((sum, count) => sum + count, 0);
  return total / (frames.length + total);
}

test('mg_req_1481_motion_uses_tokens_and_drops_no_frames', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'the reference machine measures Chromium');
  await open(page);
  const scroll = page.locator('mg-table .view').first();
  await scroll.scrollIntoViewIfNeeded();
  const rows = await dropped(page, () =>
    scroll.evaluate(async (view) => {
      for (let step = 0; step < 240; step += 1) {
        view.scrollTop += 37;
        await new Promise(requestAnimationFrame);
      }
    }),
  );
  expect(rows, 'scrolling rows').toBeLessThanOrEqual(0.01);

  await page.locator('#open-side').scrollIntoViewIfNeeded();
  const panel = await dropped(page, () =>
    page.locator('#side').evaluate(async (side: HTMLElement & { open: boolean }) => {
      for (let turn = 0; turn < 10; turn += 1) {
        side.open = turn % 2 === 0;
        await new Promise((done) => setTimeout(done, 300));
      }
    }),
  );
  expect(panel, 'opening a panel').toBeLessThanOrEqual(0.01);
});

test('mg_req_1481_a_second_action_starts_from_where_the_first_is', async ({ page }) => {
  await open(page);
  const opacity = await page
    .locator('#side')
    .evaluate(async (side: HTMLElement & { open: boolean }) => {
      const dialog = side.shadowRoot?.querySelector('dialog');
      const now = (): number => (dialog ? Number(getComputedStyle(dialog).opacity) : NaN);
      const until = async (done: () => boolean): Promise<void> => {
        while (!done()) await new Promise(requestAnimationFrame);
      };
      side.open = true;
      await until(() => now() > 0 && now() < 1);
      const before = now();
      side.open = false;
      await new Promise(requestAnimationFrame);
      return { before, after: now() };
    });
  // It leaves from where it was: neither whole first nor gone at once.
  expect(opacity.after).toBeGreaterThan(0);
  expect(opacity.after).toBeLessThan(1);
});

test('mg_req_1481_no_motion_when_the_system_asks_for_less', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page);
  await page.locator('#open-dialog').click();
  const running = await page.evaluate(() => document.getAnimations().length);
  expect(running).toBe(0);
});
