import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { THEMES } from '../../src/tokens/tokens';
import { open } from './page';

/** An approved file: its shapes, and the color of each. */
interface Drawing {
  readonly shapes: readonly string[];
  readonly colors: readonly string[];
}

for (const theme of THEMES) {
  test(`mg_req_1427_the_logo_is_the_approved_one ${theme}`, async ({ page }) => {
    await open(page, { theme });
    /** What the browser draws for a file of `spec/ui/logo/`, in the color of the text of `ink`. */
    const approved = (name: string, ink: string): Promise<Drawing> => {
      const path = new URL(`../../../spec/ui/logo/${name}.svg`, import.meta.url);
      return page.evaluate(
        ({ source, color }) => {
          const svg = new DOMParser().parseFromString(source, 'image/svg+xml').documentElement;
          document.body.append(svg);
          svg.style.color = color;
          const drawn = [...svg.querySelectorAll('circle, rect, path')];
          const found = {
            shapes: drawn.map((one) =>
              [...one.attributes]
                .filter(({ name }) => name !== 'fill')
                .map(({ name, value }) => `${name}=${value}`)
                .join(' '),
            ),
            colors: drawn.map((one) => getComputedStyle(one).fill),
          };
          svg.remove();
          return found;
        },
        { source: readFileSync(path, 'utf8'), color: ink },
      );
    };
    const logos = await page.locator('mg-logo').evaluateAll((all) =>
      all.map((logo) => {
        const drawn = [...(logo.shadowRoot?.querySelectorAll('circle, rect, path') ?? [])];
        return {
          bar: logo.hasAttribute('bar'),
          named: logo.hasAttribute('named'),
          height: logo.getBoundingClientRect().height,
          text: getComputedStyle(document.documentElement).getPropertyValue('--color-text'),
          shapes: drawn.map((one) =>
            [...one.attributes]
              .filter(({ name }) => name !== 'fill')
              .map(({ name, value }) => `${name}=${value}`)
              .join(' '),
          ),
          colors: drawn.map((one) => getComputedStyle(one).fill),
        };
      }),
    );
    expect(logos.length).toBeGreaterThan(4);
    for (const { bar, named, height, text, shapes, colors } of logos) {
      const small = height <= 32 ? 'mergus-mark-small' : 'mergus-mark';
      const file = named ? 'mergus-horizontal' : small;
      const dark = bar || theme.endsWith('dark');
      const drawing = await approved(dark ? `${file}-dark` : file, text);
      expect(shapes).toEqual(drawing.shapes);
      if (theme.startsWith('high')) {
        const ink = await approved('mergus-mark-mono', bar ? 'white' : text);
        expect(new Set(colors)).toEqual(new Set(ink.colors));
      } else {
        expect(colors).toEqual(drawing.colors);
      }
    }
  });
}

test('mg_req_1427_the_tab_and_the_icon_have_their_files', async ({ page, request }) => {
  await open(page);
  for (const [rel, name] of [
    ['icon', 'mergus-favicon'],
    ['apple-touch-icon', 'mergus-icon'],
  ] as const) {
    const href = await page.locator(`link[rel="${rel}"]`).getAttribute('href');
    const answer = await request.get(new URL(href ?? '', page.url()).href);
    expect(answer.headers()['content-type']).toContain('image/svg+xml');
    const path = new URL(`../../../spec/ui/logo/${name}.svg`, import.meta.url);
    expect(await answer.body()).toEqual(readFileSync(path));
  }
});
