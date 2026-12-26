/** The theme, the density and the language a person picks in the frame (MG-REQ-1439.4). */
import document_ from './mergus.design_tokens.json';
import { language, LANGUAGES, type Language, setLanguage } from '../text/messages';
import { apply, type Density, flatten, frameTokens, type Theme, THEMES, property } from './tokens';

/** The families of the mini-host, served in `_host/fonts.css`. */
const FONTS = ['Inter', 'Space Grotesk', 'JetBrains Mono'];

export type ThemeChoice = Theme | 'system';

export interface Preferences {
  readonly theme: ThemeChoice;
  readonly density: Density;
  readonly language: Language | 'system';
}

const KEY = 'mergus.preferences';
const DEFAULT: Preferences = { theme: 'system', density: 'comfortable', language: 'system' };

/** What the browser keeps. A value it cannot read, or that is not a choice, is the default. */
export function read(storage: Pick<Storage, 'getItem'>): Preferences {
  let kept: Partial<Record<keyof Preferences, unknown>> = {};
  try {
    const parsed: unknown = JSON.parse(storage.getItem(KEY) ?? '{}');
    if (typeof parsed === 'object' && parsed !== null) kept = parsed;
  } catch {
    // Text of another program: the defaults serve.
  }
  const pick = <T extends string>(value: unknown, choices: readonly T[], other: T): T =>
    choices.find((choice) => choice === value) ?? other;
  return {
    theme: pick(kept.theme, [...THEMES, 'system'], DEFAULT.theme),
    density: pick(kept.density, ['comfortable', 'compact'], DEFAULT.density),
    language: pick(kept.language, [...LANGUAGES, 'system'], DEFAULT.language),
  };
}

const matches = (query: string): boolean => window.matchMedia(query).matches;

/** The theme of the system. */
function systemTheme(): Theme {
  const color = matches('(prefers-color-scheme: dark)') ? 'dark' : 'light';
  return matches('(prefers-contrast: more)') ? `high-contrast-${color}` : color;
}

/** The first language of the browser that Mergus speaks, or English. */
export function systemLanguage(languages: readonly string[]): Language {
  const known = languages.map((tag) => LANGUAGES.find((one) => one === tag.split('-')[0]));
  return known.find((one) => one !== undefined) ?? 'en';
}

/** Gives the page the look and the language of `preferences`. */
export function use(preferences: Preferences): void {
  const theme = preferences.theme === 'system' ? systemTheme() : preferences.theme;
  const root = window.document.documentElement;
  apply(root, {
    tokens: flatten(document_, theme),
    theme,
    density: preferences.density,
    fonts: FONTS,
  });
  for (const [name, value] of Object.entries(frameTokens(document_, theme))) {
    root.style.setProperty(property(`mg.${name}`), value);
  }
  setLanguage(
    preferences.language === 'system' ? systemLanguage(navigator.languages) : preferences.language,
  );
  root.lang = language();
}

/** Keeps `preferences` in the browser, when it lets a page keep anything, and uses them. */
export function choose(preferences: Preferences): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(preferences));
  } catch {
    // A browser that keeps nothing still shows the choice until the page closes.
  }
  use(preferences);
}

/** Uses what the browser keeps, now and each time the system changes. */
export function start(): Preferences {
  const kept = read(localStorage);
  use(kept);
  for (const query of ['(prefers-color-scheme: dark)', '(prefers-contrast: more)']) {
    window.matchMedia(query).addEventListener('change', () => {
      use(read(localStorage));
    });
  }
  return kept;
}
