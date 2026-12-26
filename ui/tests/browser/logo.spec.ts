import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { THEMES } from '../../src/tokens/tokens';
import { open } from './page';

const PETROLEUM = { light: 'rgb(2, 95, 93)', dark: 'rgb(118, 219, 215)' };
const CORAL = 'rgb(230, 57, 70)';

/** The shapes of an approved drawing. */
const shapes = (name: string): string[] => {
  const path = new URL(`../../../spec/ui/logo/${name}.svg`, import.meta.url);
  return [...readFileSync(path, 'utf8').matchAll(/ d="([^"]+)"/g)].map((match) => match[1] ?? '');
};

for (const theme of THEMES) {
  test(`mg_req_1427_the_logo_is_the_approved_one ${theme}`, async ({ page }) => {
    await open(page, { theme });
    const logos = await page.locator('mg-logo').evaluateAll((all) =>
      all.map((logo) => {
        const paths = [...(logo.shadowRoot?.querySelectorAll('path') ?? [])];
        const word = logo.shadowRoot?.querySelector('span:last-child');
        const style = word ? getComputedStyle(word) : undefined;
        return {
          bar: logo.hasAttribute('bar'),
          height: logo.getBoundingClientRect().height,
          shapes: paths.map((path) => path.getAttribute('d')),
          colors: paths.map((path) => getComputedStyle(path).fill),
          word: word?.textContent,
          color: style?.color ?? '',
          font: `${style?.fontWeight ?? ''} ${style?.fontFamily.split(',')[0] ?? ''}`,
        };
      }),
    );
    expect(logos.length).toBeGreaterThan(3);
    for (const logo of logos) {
      const drawing = logo.height <= 32 ? 'mergus-mark-small' : 'mergus-mark';
      expect(logo.shapes).toEqual(shapes(drawing));
      expect([logo.word, logo.font]).toEqual(['mergus', '600 "Space Grotesk"']);
      const ground = logo.bar || theme === 'dark' ? 'dark' : 'light';
      const colors = theme.startsWith('high')
        ? [logo.color, logo.color]
        : [PETROLEUM[ground], CORAL];
      expect(logo.colors).toEqual(colors);
    }
  });
}
