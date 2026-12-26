import AxeBuilder from '@axe-core/playwright';
import type { Frame, Locator, Page } from '@playwright/test';
import type { Language } from '../../src/text/messages';
import type { Density, Theme } from '../../src/tokens/tokens';

export interface Look {
  readonly theme?: Theme;
  readonly density?: Density;
  readonly language?: Language;
}

/** Gives the browser the choices of a person who chose `look`. */
async function keep(page: Page, look: Look): Promise<void> {
  await page.addInitScript(
    (kept) => {
      // The frame of a piece has no storage.
      if (window.origin === 'null') return;
      if (localStorage.getItem('mergus.preferences') === null) {
        localStorage.setItem('mergus.preferences', JSON.stringify(kept));
      }
    },
    { theme: 'light', density: 'comfortable', language: 'en', ...look },
  );
}

/** Opens the catalog as a person who chose `look` sees it, with its typefaces loaded. */
export async function open(page: Page, look: Look = {}): Promise<void> {
  await keep(page, look);
  await page.goto('/catalog.html');
  await page.locator('[data-picture="navigation"]').waitFor();
  await page.evaluate(() => document.fonts.ready);
}

/** What a test changes in the server of examples (`tests/server/main.ts`). */
export interface Change {
  readonly incidents?: number;
  readonly reset?: boolean;
  readonly silent?: boolean;
  readonly session?: boolean;
  readonly used?: boolean;
  readonly many?: boolean;
  readonly now?: string;
  readonly slow?: number;
  readonly fails?: string;
  readonly empty?: string;
  readonly event?: string;
  readonly end?: boolean;
}

/** Changes the server, and gives what it was asked since the last `reset`. */
export async function server(
  page: Page,
  change: Change = {},
): Promise<{ asked: string[]; streams: number }> {
  const answer = await page.request.post('/test', { data: change });
  return (await answer.json()) as { asked: string[]; streams: number };
}

/** Opens the mini-host at `hash`, with the example sections and a server as new. */
export async function openApp(
  page: Page,
  hash = '',
  look: Look = {},
  change: Change = {},
): Promise<void> {
  await keep(page, look);
  await server(page, { reset: true, ...change });
  await page.goto(`/${hash}`);
}

/** The section that is seen, once it has drawn. */
export async function section(page: Page, id: string): Promise<Frame> {
  await page.locator(`mg-piece:not([hidden]) iframe.ready[src*="/${id}/"]`).waitFor();
  const frame = page.frames().find((one) => one.url().includes(`/mergus/${id}/`));
  if (frame === undefined) throw new Error(`${id} is not on the page`);
  return frame;
}

/** What `axe` finds in the page and in its frames, against WCAG 2.2 AA. */
export async function violations(page: Page): Promise<string[]> {
  const found = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'])
    .analyze();
  return found.violations.map(
    ({ id, nodes }) => `${id}: ${nodes.map((node) => node.html).join(' ')}`,
  );
}

/** The time of the pictures: they say how long ago something was. */
export const NOW = '2026-12-02T09:00:00Z';

/** The question that the frame shows. Its text and its buttons are in its own element. */
export const question = (page: Page): Locator => page.locator('mg-dialog#question');
