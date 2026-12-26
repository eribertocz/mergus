/** Reads a tokens document and gives its values to a page (MG-REQ-1439). */

export type Theme = 'light' | 'dark' | 'high-contrast-light' | 'high-contrast-dark';
export type Density = 'comfortable' | 'compact';

/** The four themes, in the order of the document. */
export const THEMES: readonly Theme[] = [
  'light',
  'dark',
  'high-contrast-light',
  'high-contrast-dark',
];

/** A group or a token of the Design Tokens format. */
export interface Group {
  readonly [name: string]: unknown;
}

/** Token names and their CSS values, as the messages `start` and `theme` carry them. */
export type Tokens = Readonly<Record<string, string>>;

const isGroup = (value: unknown): value is Group =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

/** The value at `path`, whose parts are names of groups. */
export function at(document: Group, path: readonly string[]): unknown {
  return path.reduce<unknown>(
    (group, name) => (isGroup(group) ? group[name] : undefined),
    document,
  );
}

const families = (value: readonly unknown[]): string =>
  value
    .map((name) => (/^[a-z-]+$/.test(String(name)) ? String(name) : `"${String(name)}"`))
    .join(', ');

/** Writes one value of a token as CSS does. */
function css(document: Group, value: unknown): string {
  if (typeof value === 'string') {
    const alias = /^\{(.+)\}$/.exec(value)?.[1];
    if (alias === undefined) return value;
    const target = at(document, alias.split('.'));
    return css(document, isGroup(target) ? target['$value'] : undefined);
  }
  if (typeof value === 'number') return String(value);
  if (Array.isArray(value)) {
    return value.every((part) => typeof part === 'number')
      ? `cubic-bezier(${value.join(', ')})`
      : families(value);
  }
  if (!isGroup(value)) throw new Error('A token has no value.');
  if (typeof value['hex'] === 'string') {
    const alpha = typeof value['alpha'] === 'number' ? Math.round(value['alpha'] * 255) : 255;
    return alpha === 255 ? value['hex'] : value['hex'] + alpha.toString(16).padStart(2, '0');
  }
  if ('unit' in value) return `${String(value['value'])}${String(value['unit'])}`;
  const part = (name: string): string => css(document, value[name]);
  return `${part('fontWeight')} ${part('fontSize')}/${part('lineHeight')} ${part('fontFamily')}`;
}

function collect(document: Group, group: Group, path: string, into: Record<string, string>): void {
  for (const [name, value] of Object.entries(group)) {
    if (name.startsWith('$') || !isGroup(value)) continue;
    const full = path === '' ? name : `${path}.${name}`;
    if ('$value' in value) into[full] = css(document, value['$value']);
    else collect(document, value, full, into);
  }
}

/** The tokens of `document` in `theme`, by name: those of the theme and those of every theme. */
export function flatten(document: Group, theme: Theme): Tokens {
  const tokens: Record<string, string> = {};
  const shared = Object.entries(document).filter(([name]) => !THEMES.includes(name as Theme));
  collect(document, Object.fromEntries(shared), '', tokens);
  collect(document, document[theme] as Group, '', tokens);
  return tokens;
}

/** What only the frame of the mini-host uses, by name; no piece may ask for it. */
export function frameTokens(document: Group, theme: Theme): Tokens {
  const tokens: Record<string, string> = {};
  const extensions = ['$extensions', 'mergus'];
  collect(document, at(document, [theme, ...extensions, 'frame']) as Group, '', tokens);
  collect(document, at(document, [...extensions, 'brand']) as Group, 'brand', tokens);
  return tokens;
}

/** The custom property of a token. */
export const property = (name: string): string => `--${name.replaceAll('.', '-')}`;

const LINE = '0 0 0 var(--stroke-1) var(--color-border)';
const SHADOW =
  '0 var(--stroke-1) var(--space-4) color-mix(in srgb, var(--color-scrim) 20%, transparent)';

/** What a host tells a piece about its look. */
export interface Look {
  readonly tokens: Tokens;
  readonly theme: Theme;
  readonly density: Density;
  /** The families the host serves in `_host/fonts.css`. */
  readonly fonts: readonly string[];
}

/**
 * Sets the look on a page. Three properties are not tokens but come from them: `--mg-row`, the
 * height of a row in the density in use; `--mg-shadow`, the one soft shadow, which is a line in
 * high contrast, where a shadow is not seen; and `--mg-font-code`, the family of the host for code. Ceyx has no token for
 * it, so without a monospaced family of the host it is that of the browser.
 */
export function apply(root: HTMLElement, look: Look): void {
  for (const [name, value] of Object.entries(look.tokens)) {
    root.style.setProperty(property(name), value);
  }
  const code = look.fonts.filter((name) => /mono|code/i.test(name)).map((name) => `"${name}"`);
  root.style.setProperty('--mg-font-code', [...code, 'monospace'].join(', '));
  root.style.setProperty('--mg-row', look.tokens[`row.${look.density}`] ?? '');
  root.style.setProperty('--mg-shadow', look.theme.startsWith('high') ? LINE : SHADOW);
  root.style.colorScheme = look.theme.endsWith('dark') ? 'dark' : 'light';
  root.dataset['theme'] = look.theme;
  root.dataset['density'] = look.density;
}
