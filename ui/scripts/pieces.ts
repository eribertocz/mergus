// The pieces of the UI (MG-REQ-1440): their definitions, the pages that load them and their
// manifest, which comes from the files that the build wrote.
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import type { Rolldown } from 'vite';
import type { Action, BackendPath, Manifest, Piece } from '../src/frame/manifest.ts';
import type { Definition } from '../src/piece/definition.ts';
import { check } from './checks.ts';
import { size } from './dist.ts';
import { LANGUAGES, texts } from './plugins.ts';

const UI = fileURLToPath(new URL('../', import.meta.url));
/** All that a piece may weigh, compressed, and its time to draw (MG-REQ-1440.3). */
const MOST = 300 * 1024;
const FIRST_DRAW = 1000;
/** `mergus ui --manifest --base` writes the real one. */
const BASE = 'https://mergus.invalid';
const PERMISSIONS = ['view', 'operate', 'change', 'promote'];
const TYPES: Readonly<Record<string, string>> = {
  html: 'text/html',
  js: 'text/javascript',
  css: 'text/css',
  svg: 'image/svg+xml',
};

/** The definitions in `folder`, by the name of the piece. */
export async function definitions(folder: string): Promise<readonly Definition[]> {
  const path = join(UI, folder);
  if (!existsSync(path)) return [];
  const names = readdirSync(path, { withFileTypes: true })
    .map((entry) => entry.name)
    .filter((name) => existsSync(join(path, name, 'piece.ts')))
    .toSorted();
  return Promise.all(
    names.map(async (name) => {
      const file = pathToFileURL(join(path, name, 'piece.ts')).href;
      const { piece } = (await import(file)) as { piece: Definition };
      if (piece.id !== name) throw new Error(`${folder}/${name} defines the piece ${piece.id}`);
      return piece;
    }),
  );
}

/** The titles of a piece and of its actions, from its message file or from the shared ones. */
function titles(id: string): ReturnType<typeof texts> {
  const own = existsSync(join(UI, `../locales/en/ui/${id}.ftl`)) ? [id] : [];
  return texts(['components', 'frame', ...own]);
}

/** What the search of the frame finds to do. */
export const actionsOf = (pieces: readonly Definition[]): readonly Action[] =>
  pieces.flatMap(({ id, actions = [] }) =>
    actions.map(({ title, route, permission }) => ({
      title: titles(id)(title),
      piece: id,
      route,
      permission,
    })),
  );

/** The page of a piece. Its host gives it an origin of its own, so all it asks for is CORS. */
export function page(id: string, chunks: ReadonlyMap<string, Rolldown.OutputChunk>): string {
  const entry = [...chunks.values()].find((chunk) => chunk.isEntry && chunk.name === id);
  if (entry === undefined) throw new Error(`the build has no ${id}`);
  const early = [...needs(entry.fileName, chunks, false)]
    .filter((name) => name !== entry.fileName)
    .map((name) => `<link rel="modulepreload" crossorigin href="../${name}">`);
  return [
    '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Mergus</title>',
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
    '<link rel="stylesheet" crossorigin href="../_host/fonts.css">',
    ...early,
    `<script type="module" crossorigin src="../${entry.fileName}"></script>`,
    '</head><body></body></html>\n',
  ].join('');
}

/** The files that a chunk loads, itself too; with `later`, those it loads later as well. */
function needs(
  file: string,
  chunks: ReadonlyMap<string, Rolldown.OutputChunk>,
  later: boolean,
  into = new Set<string>(),
): ReadonlySet<string> {
  if (into.has(file)) return into;
  into.add(file);
  const chunk = chunks.get(file);
  const next = [...(chunk?.imports ?? []), ...(later ? (chunk?.dynamicImports ?? []) : [])];
  for (const name of next) needs(name, chunks, later, into);
  return into;
}

/** The paths of every piece as one list: each path once, with all that is asked of it. */
function merged(all: readonly BackendPath[]): BackendPath[] {
  const paths = new Map<string, BackendPath>();
  for (const one of all) {
    const before = paths.get(one.template);
    const query = new Set([...(before?.query ?? []), ...(one.query ?? [])]);
    const stream = before?.stream === true || one.stream === true;
    paths.set(one.template, {
      template: one.template,
      methods: [...new Set([...(before?.methods ?? []), ...one.methods])].toSorted(),
      ...(query.size === 0 ? {} : { query: [...query].toSorted() }),
      ...(stream ? { stream } : {}),
    });
  }
  return [...paths.values()].toSorted((one, other) => (one.template < other.template ? -1 : 1));
}

/** Writes the manifest of `pieces`, whose files are in `folder`. */
export function manifest(
  pieces: readonly Definition[],
  folder: string,
  chunks: ReadonlyMap<string, Rolldown.OutputChunk>,
): Manifest {
  const version = /^\[workspace\.package\][^[]*?^version = "([^"]+)"/ms.exec(
    readFileSync(join(UI, '../Cargo.toml'), 'utf8'),
  )?.[1];
  if (version === undefined) throw new Error('Cargo.toml has no version');
  const described = pieces.map((piece): Piece => {
    const entry = [...chunks.values()].find((one) => one.isEntry && one.name === piece.id);
    const document = `${piece.id}/index.html`;
    const names = [document, ...needs(entry?.fileName ?? '', chunks, true)];
    const files = names.map((path) => ({ path, bytes: readFileSync(join(folder, path)) }));
    const bytes = files.reduce((sum, file) => sum + size(file.bytes), 0);
    if (bytes > MOST) {
      throw new Error(`MG-REQ-1440.3: ${piece.id} is ${bytes} bytes compressed, over ${MOST}`);
    }
    return {
      id: piece.id,
      kind: piece.kind,
      title: titles(piece.id)(piece.title),
      ...(piece.icon === undefined ? {} : { icon: piece.icon }),
      document,
      files: files.map((file) => ({
        path: file.path,
        sha256: createHash('sha256').update(file.bytes).digest('hex'),
        type: TYPES[file.path.split('.').at(-1) ?? ''] ?? 'application/octet-stream',
      })),
      permission: 'view',
      ...(piece.routes === undefined ? {} : { routes: piece.routes }),
      budgets: { bytes, first_draw_ms: FIRST_DRAW },
    };
  });
  const references = pieces.flatMap((piece) =>
    Object.entries(piece.references ?? {}).map(([kind, route]) => ({
      kind,
      piece: piece.id,
      route,
    })),
  );
  const kinds = references.map(({ kind }) => kind);
  if (new Set(kinds).size < kinds.length) throw new Error('two pieces show one kind of object');
  const search: readonly BackendPath[] =
    kinds.length === 0 ? [] : [{ template: '/search', methods: ['GET'], query: ['text'] }];
  const text = texts(['components', 'frame']);
  const written: Manifest = {
    contract: 'ceyx.ui_manifest',
    contract_version: '1.0.0',
    module: 'mergus',
    version,
    host: 1,
    backend: {
      base: BASE,
      paths: merged([...search, ...pieces.flatMap((piece) => piece.asks)]),
    },
    permissions: PERMISSIONS.map((name) => ({
      name,
      title: text(`permission-${name}`),
      description: text(`permission-${name}-more`),
    })),
    pieces: described,
    ...(references.length === 0 ? {} : { references, search: { path: '/search', kinds } }),
    languages: LANGUAGES,
  };
  const found = check('ceyx.ui_manifest', written);
  if (found.length > 0) throw new Error(`MG-REQ-1440.4: ${JSON.stringify(found)}`);
  return written;
}
