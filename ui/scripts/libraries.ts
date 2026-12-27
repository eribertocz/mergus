// The libraries of the UI (MG-REQ-1437): exact versions, from the npm registry, with the
// licenses that MG-REQ-1746.1 lists. With a file as argument, it writes there those that ship,
// each with the text of its license, for `NOTICES` and the SBOM (MG-REQ-1631).
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const LICENSES = [
  'Apache-2.0',
  'Apache-2.0 WITH LLVM-exception',
  'MIT',
  'MIT-0',
  'BSD-2-Clause',
  'BSD-3-Clause',
  'ISC',
  'Zlib',
  'Unicode-3.0',
  'BSL-1.0',
];
const REGISTRY = 'https://registry.npmjs.org/';

/** The libraries of the table of `ui/build.md` that the UI uses now. */
const SHIPS = [
  '@fluent/bundle',
  '@fontsource-variable/inter',
  '@fontsource-variable/jetbrains-mono',
  '@fontsource-variable/space-grotesk',
  '@tanstack/virtual-core',
  'lit',
  'lucide-static',
];
const BUILDS = [
  '@axe-core/playwright',
  '@playwright/test',
  '@types/node',
  'ajv',
  'eslint',
  'eslint-plugin-lit',
  'prettier',
  'typescript',
  'typescript-eslint',
  'vite',
  'vitest',
];

interface Entry {
  readonly version?: string;
  readonly license?: string;
  readonly dev?: boolean;
  readonly optional?: boolean;
  readonly resolved?: string;
  readonly integrity?: string;
}
export interface Lock {
  readonly packages: Readonly<Record<string, Entry>>;
}
export interface Manifest {
  readonly dependencies?: Readonly<Record<string, string>>;
  readonly devDependencies?: Readonly<Record<string, string>>;
}

const name = (path: string): string =>
  path.slice(path.lastIndexOf('node_modules/') + 'node_modules/'.length);

/** Whether a package with this license may be where it is. */
export function licensed(path: string, { license = '', dev }: Entry): boolean {
  if (LICENSES.includes(license)) return true;
  if (license === 'MPL-2.0') return dev === true;
  return license === 'OFL-1.1' && name(path).startsWith('@fontsource');
}

/** What is wrong in a manifest and its lock file. */
export function problems(manifest: Manifest, lock: Lock): string[] {
  const found: string[] = [];
  const table = [
    ['dependencies', SHIPS],
    ['devDependencies', BUILDS],
  ] as const;
  for (const [group, allowed] of table) {
    for (const [library, version] of Object.entries(manifest[group] ?? {})) {
      if (!allowed.includes(library)) {
        found.push(`${library} is not a library of \`ui/build.md\` for \`${group}\``);
      }
      if (!/^\d+\.\d+\.\d+$/.test(version)) found.push(`${library}: ${version} is not exact`);
    }
  }
  for (const [path, entry] of Object.entries(lock.packages)) {
    if (path === '') continue;
    if (entry.resolved?.startsWith(REGISTRY) !== true || entry.integrity === undefined) {
      found.push(`${path} does not come from the npm registry with its hash`);
    }
    if (!licensed(path, entry)) found.push(`${path} has the license ${entry.license ?? 'none'}`);
  }
  return found;
}

/**
 * Packages that `lit` asks for and no browser gets: the parts of a browser for a page made on a
 * server, and the types of a library that is not used.
 */
const NOT_SHIPPED = ['@lit-labs/ssr-dom-shim', '@types/trusted-types'];

/** The packages that ship, by name, with the text of their licenses. */
function shipped(lock: Lock) {
  return Object.entries(lock.packages)
    .filter(([path, entry]) => path !== '' && entry.dev !== true && entry.optional !== true)
    .filter(([path]) => !NOT_SHIPPED.includes(name(path)))
    .map(([path, { version, license }]) => {
      const folder = new URL(`../${path}/`, import.meta.url);
      const file = readdirSync(folder).find((one) => /^(licen[cs]e|copying)/i.test(one));
      if (file === undefined && license !== 'Apache-2.0') {
        throw new Error(`${path} has no file with its license`);
      }
      // The text of the Apache License is one, and this repository has it.
      const from = file === undefined ? '../../LICENSE' : new URL(file, folder);
      const text = readFileSync(new URL(from, import.meta.url), 'utf8');
      return { name: name(path), version, license, text: text.replaceAll('\r\n', '\n').trim() };
    })
    .toSorted((one, other) => (one.name < other.name ? -1 : 1));
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const read = (file: string): unknown =>
    JSON.parse(readFileSync(new URL(`../${file}`, import.meta.url), 'utf8'));
  const lock = read('package-lock.json') as Lock;
  const found = problems(read('package.json') as Manifest, lock);
  if (found.length > 0) {
    process.stderr.write(`MG-REQ-1437:\n  ${found.join('\n  ')}\n`);
    process.exitCode = 1;
  } else if (process.argv[2] !== undefined) {
    writeFileSync(process.argv[2], `${JSON.stringify(shipped(lock), null, 2)}\n`);
  }
}
