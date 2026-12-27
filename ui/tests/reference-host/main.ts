/**
 * The server of the reference host (MG-REQ-1402). It reads the manifest that the build of Mergus
 * wrote as Ceyx reads it: its schema, the hash and the size of each file, a new address at each
 * mount, and a relay to the API that adds only its statement (CON-20, CON-21, CON-22.8).
 */
import { createHash, randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import { stripTypeScriptTypes } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';
import { check, code } from '../../scripts/checks.ts';

interface Manifest {
  readonly backend: {
    readonly paths: readonly { template: string; methods: string[]; query?: string[] }[];
  };
  readonly permissions: readonly { name: string }[];
  readonly pieces: readonly {
    readonly id: string;
    readonly document: string;
    readonly files: readonly { path: string; sha256: string; type: string }[];
    readonly budgets: { readonly bytes: number };
  }[];
}

const PORT = Number(process.env['MERGUS_REFERENCE_PORT'] ?? 4180);
const API = `http://127.0.0.1:${process.env['MERGUS_UI_PORT'] ?? '4179'}/api/v1`;
const HERE = new URL('./', import.meta.url);
const FILES = fileURLToPath(new URL('../../dist-samples/', import.meta.url));
const TOKENS = JSON.parse(
  readFileSync(
    new URL('../../contracts/ceyx/design-tokens/ceyx.design_tokens.json', import.meta.url),
    'utf8',
  ),
) as Group;
const FONTS = '@font-face{font-family:"Reference";src:local("DejaVu Sans"),local("Arial")}';

const manifest = JSON.parse(readFileSync(join(FILES, 'ceyx.ui_manifest.json'), 'utf8')) as Manifest;
const refused = check('ceyx.ui_manifest', manifest);
if (refused.length > 0) throw new Error(`the manifest is refused: ${JSON.stringify(refused)}`);
const bytes = new Map<string, Buffer>();
for (const { id, files, budgets } of manifest.pieces) {
  let size = 0;
  for (const { path, sha256 } of files) {
    const file = readFileSync(join(FILES, 'pieces', path));
    if (createHash('sha256').update(file).digest('hex') !== sha256) {
      throw new Error(`${path} is another file than the one declared`);
    }
    size += gzipSync(file, { level: 9 }).length;
    bytes.set(path, file);
  }
  if (size !== budgets.bytes || size > 300 * 1024) throw new Error(`${id} weighs ${size}`);
}

interface Group {
  readonly [name: string]: unknown;
}

/** The value of a token as CSS writes it: the names of `ceyx.design_tokens`, with their values. */
function css(value: unknown): string {
  if (typeof value === 'string') {
    const alias = /^\{(.+)\}$/.exec(value)?.[1];
    if (alias === undefined) return value;
    const target = alias
      .split('.')
      .reduce<unknown>((group, name) => (group as Group | undefined)?.[name], TOKENS);
    return css((target as Group)['$value']);
  }
  if (Array.isArray(value)) {
    return value.every((one) => typeof one === 'number')
      ? `cubic-bezier(${value.join(',')})`
      : value.map((one) => JSON.stringify(one)).join(',');
  }
  if (typeof value !== 'object' || value === null) return String(value);
  const part = value as Group;
  if (typeof part['hex'] === 'string') return part['hex'];
  if ('unit' in part) return `${String(part['value'])}${String(part['unit'])}`;
  const of = (name: string): string => css(part[name]);
  return `${of('fontWeight')} ${of('fontSize')}/${of('lineHeight')} ${of('fontFamily')}`;
}

function flat(group: Group, path = ''): [string, string][] {
  return Object.entries(group).flatMap(([name, value]) => {
    if (name.startsWith('$') || typeof value !== 'object' || value === null) return [];
    const full = path === '' ? name : `${path}.${name}`;
    return '$value' in value ? [[full, css(value['$value'])]] : flat(value as Group, full);
  });
}

const THEMES = ['light', 'dark', 'high-contrast-light', 'high-contrast-dark'];
const theme = (name: string): Record<string, string> => {
  const shared = Object.fromEntries(
    Object.entries(TOKENS).filter(([one]) => !THEMES.includes(one)),
  );
  return Object.fromEntries([...flat(shared), ...flat(TOKENS[name] as Group)]);
};

/** The addresses in use, and the piece of each. */
const mounts = new Map<string, string>();

function send(response: ServerResponse, status: number, type: string, body: string | Buffer): void {
  response.writeHead(status, { 'Content-Type': type, 'Cache-Control': 'no-store' });
  response.end(body);
}

function mount(response: ServerResponse, piece: string): void {
  const found = manifest.pieces.find(({ id }) => id === piece);
  const address = `/m/${randomBytes(32).toString('hex')}/`;
  mounts.set(address, piece);
  const start = {
    language: 'es',
    formats: 'es-PE',
    theme: 'dark',
    density: 'compact',
    tokens: theme('dark'),
    fonts: ['Reference'],
    route: '/',
    permissions: manifest.permissions.map(({ name }) => name),
    host: 1,
  };
  const body = JSON.stringify({ address, document: found?.document, start });
  send(response, 200, 'application/json', body);
}

function file(request: IncomingMessage, response: ServerResponse, path: string): void {
  const [, address = '', name = ''] = /^(\/m\/[0-9a-f]{64}\/)(.+)$/.exec(path) ?? [];
  const piece = manifest.pieces.find(({ id }) => id === mounts.get(address));
  const declared = piece?.files.find((one) => one.path === name);
  const fonts = piece !== undefined && name === '_host/fonts.css';
  const page = name === piece?.document;
  if (
    !fonts &&
    (declared === undefined || (page && request.headers['sec-fetch-dest'] !== 'iframe'))
  ) {
    send(response, 404, 'text/plain', '');
    return;
  }
  const at = `http://127.0.0.1:${PORT}${address}`;
  response.writeHead(200, {
    'Content-Type': fonts ? 'text/css' : (declared?.type ?? ''),
    'Content-Security-Policy':
      `sandbox allow-scripts; default-src 'none'; script-src ${at}; style-src ${at}; ` +
      `img-src ${at}; font-src ${at}; connect-src 'none'; worker-src 'none'; frame-src 'none'; ` +
      "object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
    'Cross-Origin-Resource-Policy': 'same-origin',
    'X-Content-Type-Options': 'nosniff',
    'Access-Control-Allow-Origin': 'null',
    'Cache-Control': 'no-store',
    'Referrer-Policy': 'no-referrer',
  });
  response.end(fonts ? FONTS : bytes.get(name));
}

interface Ask {
  readonly method: string;
  readonly path: string;
  readonly query?: readonly { name: string; value: string }[];
  readonly content_type?: string;
  readonly body?: string;
}

async function relay(request: IncomingMessage, response: ServerResponse): Promise<void> {
  let text = '';
  for await (const part of request) text += String(part);
  const ask = JSON.parse(text) as Ask;
  const segments = ask.path.split('/');
  const path = manifest.backend.paths.find(
    ({ template, methods, query = [] }) =>
      methods.includes(ask.method) &&
      template.split('/').length === segments.length &&
      template.split('/').every((one, index) => one.startsWith('{') || one === segments[index]) &&
      (ask.query ?? []).every(({ name }) => query.includes(name)),
  );
  if (path === undefined) {
    send(response, 421, 'application/json', readFileSync(new URL('refused.json', HERE)));
    return;
  }
  const query = new URLSearchParams((ask.query ?? []).map(({ name, value }) => [name, value]));
  const stop = new AbortController();
  response.on('close', () => {
    stop.abort();
  });
  try {
    const answer = await fetch(`${API}${ask.path}?${query.toString()}`, {
      method: ask.method,
      headers: {
        'Ceyx-Statement': 'example',
        ...(ask.content_type === undefined ? {} : { 'Content-Type': ask.content_type }),
      },
      signal: stop.signal,
      ...(ask.body === undefined ? {} : { body: ask.body }),
    });
    response.writeHead(answer.status, {
      'Content-Type': answer.headers.get('Content-Type') ?? 'application/json',
    });
    for await (const part of answer.body ?? []) response.write(part);
  } catch {
    // The piece left, or the API ended: so does the answer.
  }
  response.end();
}

const read = (name: string): string => readFileSync(new URL(name, HERE), 'utf8');

createServer((request, response) => {
  const url = new URL(request.url ?? '/', `http://127.0.0.1:${PORT}`);
  const path = url.pathname;
  if (path === '/mount') mount(response, url.searchParams.get('piece') ?? '');
  else if (path === '/relay') void relay(request, response);
  else if (path === '/theme') {
    const name = url.searchParams.get('name') ?? 'light';
    send(response, 200, 'application/json', JSON.stringify(theme(name)));
  } else if (path === '/checks.js') send(response, 200, 'text/javascript', code());
  else if (path === '/host.js') {
    send(response, 200, 'text/javascript', stripTypeScriptTypes(read('host.ts')));
  } else if (path === '/host.css') send(response, 200, 'text/css', read('host.css'));
  else if (path === '/') send(response, 200, 'text/html', read('index.html'));
  else file(request, response, path);
}).listen(PORT, '127.0.0.1');
