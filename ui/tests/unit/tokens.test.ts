import { createHash } from 'node:crypto';
import { describe, expect, test } from 'vitest';
import { contrast } from '../../src/tokens/contrast';
import { at, flatten, frameTokens, type Group, property, THEMES } from '../../src/tokens/tokens';
import { bytes, CEYX, code, document, drawn, files, MERGUS, pieces } from './sources';

/** What `apply` sets from the tokens, and the hover the frame gives. */
const DERIVED = ['--mg-row', '--mg-shadow', '--mg-font-code', '--mg-action-hover'];
/** What the style of every component sets: the least height of what a person presses. */
const BASE = ['--mg-control'];
/** What a page gives a component. */
const OWN = ['--mg-table-height', '--columns', '--columns-phone'];

const used = (path: string): string[] =>
  [...code(path).matchAll(/var\(\s*(--[\w-]+)/g)].map((match) => match[1] ?? '');

/** The shape of a document: the path and the type of each token. */
function shape(group: Group, path = ''): string[] {
  return Object.entries(group).flatMap(([name, value]) => {
    if (name.startsWith('$') || typeof value !== 'object' || value === null) return [];
    const token = value as Group;
    const full = `${path}/${name}`;
    return '$value' in token ? [`${full}: ${String(token['$type'])}`] : shape(token, full);
  });
}

describe('mg_req_1439', () => {
  test('mg_req_1439_pieces_use_shared_token_names', () => {
    for (const tokens of [MERGUS, CEYX]) {
      const names = new Set(THEMES.flatMap((theme) => Object.keys(flatten(tokens, theme))));
      const known = new Set([...[...names].map(property), ...DERIVED, ...BASE, ...OWN]);
      const missing = pieces().flatMap((path) =>
        used(path)
          .filter((name) => !known.has(name))
          .map((name) => `${path}: ${name}`),
      );
      expect(missing).toEqual([]);
    }
  });

  test('mg_req_1439_the_two_documents_have_one_structure', () => {
    expect(shape(MERGUS)).toEqual(shape(CEYX));
    for (const theme of THEMES) {
      const pairs = [theme, '$extensions', 'ceyx', 'pairs'];
      expect(at(MERGUS, pairs)).toEqual(at(CEYX, pairs));
    }
  });

  test('mg_req_1439_a_state_looks_the_same_in_both', () => {
    const state = /^color\.(positive|negative|warning|highlight|chart\.)/;
    for (const theme of THEMES) {
      const ceyx = flatten(CEYX, theme);
      const names = Object.keys(ceyx).filter((name) => state.test(name));
      expect(names.length).toBeGreaterThan(8);
      const mergus = flatten(MERGUS, theme);
      for (const name of names) expect(mergus[name], `${theme} ${name}`).toBe(ceyx[name]);
    }
  });

  test('mg_req_1439_the_contracts_of_ceyx_are_unchanged', () => {
    const source = document('contracts/ceyx/SOURCE.json') as {
      commit: string;
      sha256: Record<string, string>;
    };
    expect(source.commit).toMatch(/^[0-9a-f]{40}$/);
    const found = files('contracts/ceyx')
      .filter((path) => !path.endsWith('SOURCE.json'))
      .map((path) => [
        path.slice('contracts/ceyx/'.length),
        createHash('sha256').update(bytes(path)).digest('hex'),
      ]);
    expect(Object.fromEntries(found)).toEqual(source.sha256);
  });

  test('mg_req_1439_no_source_writes_a_color_a_family_or_a_size', () => {
    const refused = [
      /#[0-9a-f]{3,8}\b(?=\s*[;,)'"])/i,
      /\b(?:rgb|rgba|hsl|hsla|oklch|oklab|lab|lch|hwb)\(/i,
      /(?:^|[\s:(,-])(?:\d*\.)?\d+(?:px|r?em|pt)\b/m,
      /font-family:(?!\s*var\()/,
      /(?:color|background|border|fill|stroke|outline)[\w-]*:\s*(?:white|black|gray|grey|red|green|blue)\b/,
    ];
    const allowed = [
      // A condition of a media query cannot read a property: it is `breakpoint.medium`.
      /@media \(width < 640px\)/g,
      // Where data decides the place, in pixels the browser measured.
      /`[^`]*\$\{[^}]*\}px[^`]*`/g,
    ];
    const found = drawn().flatMap((path) => {
      const source = allowed.reduce((left, part) => left.replace(part, ''), code(path));
      return refused.flatMap((pattern) => {
        const match = pattern.exec(source);
        return match === null ? [] : [`${path}: ${match[0].trim()}`];
      });
    });
    expect(found).toEqual([]);
    expect(flatten(MERGUS, 'light')['breakpoint.medium']).toBe('640px');
  });
});

describe('mg_req_1480', () => {
  const VALUES: Record<string, readonly [string, string]> = {
    action: ['#007199', '#10BFFF'],
    focus: ['#007199', '#10BFFF'],
    'text-on-action': ['#FFFFFF', '#04181F'],
    'surface-dimmed': ['#F7FBFC', '#061015'],
    'surface-sunken': ['#F7FBFC', '#061015'],
    surface: ['#FFFFFF', '#111E24'],
    'surface-raised-1': ['#FFFFFF', '#111E24'],
    text: ['#111E24', '#EFF4F7'],
    'text-dimmed': ['#506169', '#99A7AF'],
    'text-muted': ['#506169', '#99A7AF'],
    border: ['#DCE4E9', '#2A3B43'],
    'grid-line': ['#DCE4E9', '#2A3B43'],
    'border-control': ['#72838C', '#72838C'],
  };
  const FRAME: Record<string, readonly [string, string]> = {
    'bar-surface': ['#111E24', '#111E24'],
    'bar-text': ['#99A7AF', '#99A7AF'],
    'bar-selected-surface': ['#2A3B43', '#2A3B43'],
    'bar-selected-text': ['#FFFFFF', '#FFFFFF'],
    'action-hover': ['#025A7B', '#75D1FF'],
    'bar-selected-mark': ['#10BFFF', '#10BFFF'],
    'logo-dots': ['#111E24', '#EFF4F7'],
    'logo-bar': ['#028CBC', '#10BFFF'],
  };

  test('mg_req_1480_palette_values_and_contrast', () => {
    (['light', 'dark'] as const).forEach((theme, index) => {
      const tokens = flatten(MERGUS, theme);
      for (const [name, values] of Object.entries(VALUES)) {
        expect(tokens[`color.${name}`], `${theme} ${name}`).toBe(values[index]?.toLowerCase());
      }
      const frame = frameTokens(MERGUS, theme);
      for (const [name, values] of Object.entries(FRAME)) {
        expect(frame[name], `${theme} ${name}`).toBe(values[index]?.toLowerCase());
      }
    });

    for (const theme of THEMES) {
      const high = theme.startsWith('high');
      const least = { text: high ? 7 : 4.5, large_text: high ? 7 : 4.5, mark: high ? 4.5 : 3 };
      const frame = frameTokens(MERGUS, theme);
      const tokens = flatten(MERGUS, theme);
      const value = (name: string): string => frame[name] ?? tokens[`color.${name}`] ?? '';
      const pairs = ['ceyx', 'mergus'].flatMap(
        (owner) =>
          at(MERGUS, [theme, '$extensions', owner, 'pairs']) as {
            foreground: string;
            background: string;
            kind: keyof typeof least;
          }[],
      );
      expect(pairs.length).toBeGreaterThan(60);
      const low = pairs
        .map((pair) => ({
          ...pair,
          ratio: contrast(value(pair.foreground), value(pair.background)),
        }))
        .filter(({ kind, ratio }) => !(ratio >= least[kind]));
      expect(low, theme).toEqual([]);
    }
  });

  test('mg_req_1480_high_contrast_takes_the_next_step_of_the_scale', () => {
    for (const [theme, value] of [
      ['high-contrast-light', '#025a7b'],
      ['high-contrast-dark', '#75d1ff'],
    ] as const) {
      const tokens = flatten(MERGUS, theme);
      expect([tokens['color.action'], tokens['color.focus']]).toEqual([value, value]);
    }
  });

  test('mg_req_1480_every_color_is_of_the_two_scales_or_of_ceyx', () => {
    const scales =
      'eef9ff d5f0ff ace2ff 75d1ff 10bfff 05a6de 028cbc 007199 025a7b 0f4359 0b2a39 ' +
      'f7fbfc eff4f7 dce4e9 c1cdd3 99a7af 72838c 506169 2a3b43 1a2930 111e24 061015 ffffff 04181f';
    const state = /^color\.(positive|negative|warning|highlight|chart\.)/;
    for (const theme of THEMES) {
      const all = { ...flatten(MERGUS, theme), ...frameTokens(MERGUS, theme) };
      const other = Object.entries(all).filter(([name, value]) => {
        const hex = /^#([0-9a-f]{6})/.exec(value)?.[1];
        return hex !== undefined && !state.test(name) && !scales.includes(hex);
      });
      expect(other, theme).toEqual([]);
    }
  });

  test('mg_req_1480_the_contrast_is_that_of_wcag', () => {
    expect(contrast('#000000', '#ffffff')).toBeCloseTo(21, 5);
    expect(contrast('#777777', '#ffffff')).toBeCloseTo(4.478, 3);
  });

  test('mg_req_1480_only_the_frame_asks_for_its_colors', () => {
    const own = [...Object.keys(frameTokens(MERGUS, 'light'))].map((name) =>
      property(`mg.${name}`),
    );
    const asked = pieces().flatMap((path) => used(path).filter((name) => own.includes(name)));
    // The main button takes its hover from a page that gives one, and has its own without it.
    expect(new Set(asked)).toEqual(new Set(['--mg-action-hover']));
    // The colors of the logo are in nothing else.
    const logo = drawn().filter((path) => /--mg-(bar-)?logo-/.test(code(path)));
    expect(logo).toEqual(['src/frame/logo.ts']);
  });
});

describe('mg_req_1481', () => {
  test('mg_req_1481_motion_has_one_curve_and_two_times', () => {
    const tokens = flatten(MERGUS, 'light');
    const values = (group: string): string[] =>
      Object.keys(tokens)
        .filter((name) => name.startsWith(`${group}.`))
        .map((name) => tokens[name] ?? '');
    expect(new Set(values('easing'))).toEqual(new Set(['cubic-bezier(0.2, 0.8, 0.2, 1)']));
    expect(new Set(values('duration'))).toEqual(new Set(['120ms', '200ms']));
  });

  test('mg_req_1481_components_move_only_opacity_and_place', () => {
    const TIME = String.raw`(?:var\(--duration-(?:touch|open|move)\)|calc\(var\(--duration-open\) \* \d+\))`;
    const EASE = String.raw`var\(--easing-(?:enter|exit|move)\)`;
    const one = new RegExp(
      `^(?:(?:opacity|transform) ${TIME} ${EASE}|(?:display|overlay) ${TIME} allow-discrete|none !important|none)$`,
    );
    const loop = new RegExp(`^\\w+ ${TIME} ${EASE} infinite$`);
    let count = 0;
    for (const path of drawn()) {
      const source = code(path);
      for (const [, kind, value] of source.matchAll(/\b(transition|animation):([^;]+);/g)) {
        for (const part of (value ?? '').split(/,(?![^(]*\))/)) {
          const plain = part.replace(/\s+/g, ' ').trim();
          count += 1;
          const allowed = one.test(plain) || (kind === 'animation' && loop.test(plain));
          expect(allowed, `${path}: ${kind ?? ''} ${plain}`).toBe(true);
        }
      }
      expect(source, path).not.toMatch(/gradient\(|\.animate\(|scroll-behavior|\btransition-/);
      for (const [, frames] of source.matchAll(/@keyframes \w+ \{([^]*?\})\s*\}/g)) {
        const moved = [...(frames ?? '').matchAll(/([\w-]+):/g)].map((match) => match[1]);
        expect(new Set(moved), path).toEqual(new Set(['transform']));
      }
    }
    expect(count).toBeGreaterThan(10);
  });
});
