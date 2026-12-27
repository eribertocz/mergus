/** The theme, the density and the language a person picks in the frame (MG-REQ-1439.4). */
import document_ from './mergus.design_tokens.json';
import { language, LANGUAGES, type Language, setLanguage } from '../text/messages';
import {
  apply,
  type Density,
  flatten,
  frameTokens,
  type Look,
  property,
  type Theme,
  THEMES,
} from './tokens';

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

/** The language of `preferences`. */
export const languageOf = ({ language: chosen }: Preferences): Language =>
  chosen === 'system' ? systemLanguage(navigator.languages) : chosen;

/** The look of `preferences`, as a host tells it to a piece. */
export function lookOf(preferences: Preferences): Look {
  const theme = preferences.theme === 'system' ? systemTheme() : preferences.theme;
  return {
    tokens: flatten(document_, theme),
    theme,
    density: preferences.density,
    fonts: FONTS,
  };
}

/** Gives the page the look and the language of `preferences`. */
export function use(preferences: Preferences): void {
  const look = lookOf(preferences);
  const root = window.document.documentElement;
  apply(root, look);
  for (const [name, value] of Object.entries(frameTokens(document_, look.theme))) {
    root.style.setProperty(property(`mg.${name}`), value);
  }
  setLanguage(languageOf(preferences));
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

/** Uses what the browser keeps, now and each time the system changes, which `changed` hears. */
export function start(changed: () => void = () => undefined): Preferences {
  const kept = read(localStorage);
  use(kept);
  for (const query of ['(prefers-color-scheme: dark)', '(prefers-contrast: more)']) {
    window.matchMedia(query).addEventListener('change', () => {
      use(read(localStorage));
      changed();
    });
  }
  return kept;
}
