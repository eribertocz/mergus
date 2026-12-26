import { afterEach, describe, expect, test } from 'vitest';
import { moved } from '../../src/components/base';
import { language, onLanguage, setLanguage, text } from '../../src/text/messages';
import { read, systemLanguage } from '../../src/tokens/preferences';
import { definitions } from '../../scripts/pieces.ts';
import { code, drawn, samples, text as file } from './sources';

const keys = (name: string): string[] =>
  ['components', 'frame'].flatMap((one) =>
    [...file(`../locales/${name}/ui/${one}.ftl`).matchAll(/^([a-z][\w-]*) =/gm)].map(
      (match) => match[1] ?? '',
    ),
  );

describe('texts', () => {
  afterEach(() => {
    setLanguage('en');
  });

  test('every key is in both languages, and every key used exists', async () => {
    expect(keys('es')).toEqual(keys('en'));
    const known = new Set(keys('en'));
    const asked = [...drawn(), ...samples()].flatMap((path) =>
      [...code(path).matchAll(/\btext\(\s*(?:[\w.]+ \? '([^']+)' : )?'([^']+)'/g)].flatMap(
        (match) => [match[1] ?? '', match[2] ?? ''],
      ),
    );
    // The build reads these for the manifest.
    const titles = (await definitions('tests/pieces')).flatMap(({ title, actions = [] }) => [
      title,
      ...actions.map((action) => action.title),
    ]);
    const permissions = ['view', 'operate', 'change', 'promote'].flatMap((name) => [
      `permission-${name}`,
      `permission-${name}-more`,
    ]);
    const used = [...asked, ...titles, ...permissions].filter((key) => key !== '');
    expect(used.filter((key) => !known.has(key))).toEqual([]);
    const page = ['unsupported-title', 'unsupported-text'];
    expect([...known].filter((key) => !used.includes(key) && !page.includes(key))).toEqual([]);
  });

  test('a change of language tells who listens, until it stops', () => {
    const heard: string[] = [];
    const stop = onLanguage(() => heard.push(text('close')));
    setLanguage('es');
    stop();
    setLanguage('en');
    expect(heard).toEqual(['Cerrar']);
    expect(language()).toBe('en');
    expect(text('sample-customer-number', { number: 7 })).toBe('Customer 7');
    expect(text('no-such-key')).toBe('no-such-key');
  });
});

describe('mg_req_1439', () => {
  test('mg_req_1439_what_the_browser_keeps_is_checked', () => {
    const kept = (value: string | null) => read({ getItem: () => value });
    const system = { theme: 'system', density: 'comfortable', language: 'system' };
    for (const value of [null, 'not json', '[]', 'null', '{"theme":"pink","density":4}']) {
      expect(kept(value)).toEqual(system);
    }
    const chosen = { theme: 'dark', density: 'compact', language: 'es' };
    expect(kept(JSON.stringify(chosen))).toEqual(chosen);
    expect(systemLanguage(['fr-FR', 'es-PE', 'en'])).toBe('es');
    expect(systemLanguage(['fr'])).toBe('en');
  });
});

describe('mg_req_1455', () => {
  test('mg_req_1455_the_arrows_go_around_a_row', () => {
    expect(moved('ArrowRight', 2, 3)).toBe(0);
    expect(moved('ArrowUp', 0, 3)).toBe(2);
    expect(moved('Home', 2, 3)).toBe(0);
    expect(moved('End', 0, 3)).toBe(2);
    expect(moved('a', 0, 3)).toBeUndefined();
  });
});
