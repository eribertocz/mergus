// The files of `dist/` (MG-REQ-1436, MG-REQ-1438.4): their names, their size and, with
// `--twice`, that a second build gives the same bytes.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { gzipSync } from 'node:zlib';

const KIB = 1024;
/** All that is embedded, compressed (MG-REQ-1436.4). */
const MOST = 6 * KIB * KIB;
/** What the first screen asks for, compressed (MG-REQ-1438.4). */
const MOST_FIRST = 200 * KIB;
/**
 * The names that others ask for, and so have no hash: the page, the style that is part of the
 * contract of the host (MG-REQ-1439.5), the manifest and the page of each piece.
 */
const FIXED = /^(index\.html|_host\/fonts\.css|ceyx\.ui_manifest\.json|pieces\/\w+\/index\.html)$/;

/** The files of a build, by their path from its folder. */
export type Files = ReadonlyMap<string, Buffer>;

/** Reads the files under `folder`. */
export function read(folder: string): Files {
  const files: [string, Buffer][] = readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name))
    .map((path) => [relative(folder, path).replaceAll('\\', '/'), readFileSync(path)]);
  return new Map(files.toSorted(([one], [other]) => (one < other ? -1 : 1)));
}

/** The compressed size of a file. */
export const size = (bytes: Buffer): number => gzipSync(bytes, { level: 9 }).length;

/** What is wrong in the files of a build. */
export function problems(files: Files): string[] {
  const found: string[] = [];
  for (const name of files.keys()) {
    if (!FIXED.test(name) && !/-[\w-]{8,}\.\w+$/.test(name)) {
      found.push(`MG-REQ-1436.3: the name of ${name} has no hash of its content`);
    }
  }
  const sizes = new Map([...files].map(([name, bytes]) => [name, size(bytes)]));
  const all = [...sizes.values()].reduce((sum, one) => sum + one, 0);
  if (all > MOST) found.push(`MG-REQ-1436.4: ${all} bytes compressed, more than ${MOST}`);
  const page = files.get('index.html')?.toString('utf8');
  if (page === undefined) return [...found, 'MG-REQ-1436.1: there is no index.html'];
  // A page of Latin text asks for one file of each typeface, and the first section for its own.
  const home = files.get('pieces/home/index.html')?.toString('utf8') ?? '';
  const asks = (name: string): boolean =>
    page.includes(name) ||
    home.includes(name.replace(/^pieces\//, '../')) ||
    /^(index\.html|ceyx\.ui_manifest\.json|pieces\/home\/index\.html)$/.test(name) ||
    /-latin-[^-]+\.woff2$/.test(name);
  const first = [...sizes].filter(([name]) => asks(name));
  const asked = first.reduce((sum, [, one]) => sum + one, 0);
  if (asked > MOST_FIRST) {
    found.push(`MG-REQ-1438.4: the first screen is ${asked} bytes compressed, over ${MOST_FIRST}`);
  }
  return found;
}

/** The files that differ between two builds. */
export function differences(one: Files, other: Files): string[] {
  const names = new Set([...one.keys(), ...other.keys()]);
  return [...names]
    .filter((name) => {
      const [here, there] = [one.get(name), other.get(name)];
      return here === undefined || there === undefined || !here.equals(there);
    })
    .map((name) => `MG-REQ-1436.3: two builds give another ${name}`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const root = fileURLToPath(new URL('../', import.meta.url));
  const files = read(join(root, 'dist'));
  const found = problems(files);
  if (process.argv.includes('--twice')) {
    const again = mkdtempSync(join(tmpdir(), 'mergus-ui-'));
    execFileSync(process.execPath, [join(root, 'scripts/build.ts'), '--out', again], {
      cwd: root,
      stdio: 'inherit',
    });
    found.push(...differences(files, read(again)));
    rmSync(again, { recursive: true });
  }
  if (found.length > 0) {
    process.stderr.write(`${found.join('\n')}\n`);
    process.exitCode = 1;
  }
}
