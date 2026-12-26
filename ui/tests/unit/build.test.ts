import { randomBytes } from 'node:crypto';
import { describe, expect, test } from 'vitest';
import { differences, problems as wrong } from '../../scripts/dist';
import { licensed, type Lock, problems } from '../../scripts/libraries';
import { document } from './sources';

const REGISTRY = 'https://registry.npmjs.org/';

describe('mg_req_1437', () => {
  test('mg_req_1437_the_libraries_of_this_repository_pass', () => {
    expect(
      problems(document('package.json'), document('package-lock.json') as unknown as Lock),
    ).toEqual([]);
  });

  test('mg_req_1437_a_library_out_of_the_rules_fails', () => {
    const good = { resolved: `${REGISTRY}a.tgz`, integrity: 'sha512-x', license: 'MIT' };
    const packages = {
      '': {},
      'node_modules/a': good,
      'node_modules/b': { ...good, resolved: 'git+ssh://b' },
      'node_modules/c': { ...good, license: 'GPL-3.0' },
    };
    const manifest = { dependencies: { lit: '^3.0.0', jquery: '3.7.1' } };
    expect(problems(manifest, { packages })).toEqual([
      'lit: ^3.0.0 is not exact',
      'jquery is not a library of `ui/build.md` for `dependencies`',
      'node_modules/b does not come from the npm registry with its hash',
      'node_modules/c has the license GPL-3.0',
    ]);
    const mozilla = { license: 'MPL-2.0' };
    expect(licensed('node_modules/a', { ...mozilla, dev: true })).toBe(true);
    expect(licensed('node_modules/a', mozilla)).toBe(false);
    const font = { license: 'OFL-1.1' };
    expect(licensed('node_modules/@fontsource-variable/inter', font)).toBe(true);
    expect(licensed('node_modules/a', font)).toBe(false);
  });
});

describe('mg_req_1436', () => {
  test('mg_req_1436_names_and_sizes_of_the_build', () => {
    const page = Buffer.from('<script src="./assets/index-abcdefgh.js"></script>');
    const good = new Map([
      ['index.html', page],
      ['_host/fonts.css', Buffer.from('')],
      ['assets/index-abcdefgh.js', Buffer.from('1')],
    ]);
    expect(wrong(good)).toEqual([]);
    expect(wrong(new Map([['a.js', page]]))).toHaveLength(2);
    const heavy = new Map([...good, ['assets/index-abcdefgh.js', randomBytes(201 * 1024)]]);
    expect(wrong(heavy)).toEqual([expect.stringContaining('MG-REQ-1438.4')]);
    const huge = new Map([...good, ['assets/other-abcdefgh.js', randomBytes(6 * 1024 * 1024)]]);
    expect(wrong(huge)).toEqual([expect.stringContaining('MG-REQ-1436.4')]);
    expect(differences(good, good)).toEqual([]);
    expect(differences(good, heavy)).toHaveLength(1);
    expect(differences(good, new Map())).toHaveLength(3);
  });
});
