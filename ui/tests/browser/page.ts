import type { Page } from '@playwright/test';
import type { Language } from '../../src/text/messages';
import type { Density, Theme } from '../../src/tokens/tokens';

export interface Look {
  readonly theme?: Theme;
  readonly density?: Density;
  readonly language?: Language;
}

/** Opens the catalog as a person who chose `look` sees it, with its typefaces loaded. */
export async function open(page: Page, look: Look = {}): Promise<void> {
  await page.addInitScript(
    (kept) => {
      if (localStorage.getItem('mergus.preferences') === null) {
        localStorage.setItem('mergus.preferences', JSON.stringify(kept));
      }
    },
    { theme: 'light', density: 'comfortable', language: 'en', ...look },
  );
  await page.goto('/');
  await page.locator('[data-picture="navigation"]').waitFor();
  await page.evaluate(() => document.fonts.ready);
}
