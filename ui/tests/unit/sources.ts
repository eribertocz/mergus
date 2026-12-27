/** The files the checks of the tokens read. */
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { Group } from '../../src/tokens/tokens';

const root = fileURLToPath(new URL('../../', import.meta.url));

export const text = (path: string): string => readFileSync(root + path, 'utf8');
export const bytes = (path: string): Buffer => readFileSync(root + path);

export const files = (folder: string): string[] =>
  readdirSync(root + folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => `${entry.parentPath}/${entry.name}`.replaceAll('\\', '/').slice(root.length));

const has = (folder: string): boolean => existsSync(root + folder);

export const document = (path: string): Group => JSON.parse(text(path)) as Group;
export const MERGUS = document('src/tokens/mergus.design_tokens.json');
export const CEYX = document('contracts/ceyx/design-tokens/ceyx.design_tokens.json');

/** The sources a piece is made of. The frame and the catalog are the host's. */
export const pieces = (): string[] =>
  ['src/components', 'src/piece', 'src/sections']
    .filter(has)
    .flatMap(files)
    .filter((path) => path.endsWith('.ts'));
export const drawn = (): string[] => [...pieces(), ...files('src/frame'), ...files('src/catalog')];

/** The example sections of the tests. */
export const samples = (): string[] => files('tests/pieces');

/** A source without its comments. */
export const code = (path: string): string =>
  text(path)
    .replace(/\/\*[^]*?\*\//g, '')
    .replace(/^\s*\/\/.*$/gm, '');
