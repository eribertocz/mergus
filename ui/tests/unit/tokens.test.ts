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
    action: ['#025F5D', '#76DBD7'],
    focus: ['#025F5D', '#76DBD7'],
    'text-on-action': ['#FFFFFF', '#06201F'],
    'surface-dimmed': ['#F8F5F1', '#0B1214'],
    'surface-sunken': ['#F8F5F1', '#0B1214'],
    surface: ['#FFFFFF', '#121C1F'],
    'surface-raised-1': ['#FFFFFF', '#121C1F'],
    text: ['#0E1A1C', '#F5F1EC'],
    'text-dimmed': ['#55666B', '#9AABB0'],
    'text-muted': ['#55666B', '#9AABB0'],
    border: ['#E4DED6', '#24343A'],
    'grid-line': ['#E4DED6', '#24343A'],
    'border-control': ['#7D898C', '#6B7D82'],
  };
  const FRAME: Record<string, readonly [string, string]> = {
    'bar-surface': ['#0E1A1C', '#121C1F'],
    'bar-text': ['#9AABB0', '#9AABB0'],
    'bar-selected-surface': ['#24343A', '#24343A'],
    'bar-selected-text': ['#FFFFFF', '#FFFFFF'],
    'action-hover': ['#004D4B', '#97E9E5'],
    'bar-selected-mark': ['#F2B8A2', '#F2B8A2'],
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
    const coral = drawn().filter((path) => code(path).includes('--mg-brand-coral'));
    expect(coral).toEqual(['src/frame/logo.ts']);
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
