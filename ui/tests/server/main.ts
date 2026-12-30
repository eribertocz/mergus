/**
 * A server of examples for the tests of the UI: the files of `dist-samples/` as `mergus ui` gives
 * them, with the headers of MG-REQ-1406 and MG-REQ-1456, and an API of examples. `POST /test`
 * makes it fail as a test needs.
 */
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import { existsSync, readFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { POLICY } from '../../scripts/plugins.ts';
import type { Manifest } from '../../src/frame/manifest.ts';
import { lists, project, runs, search, setNow, status } from './examples.ts';

const PORT = Number(process.env['MERGUS_UI_PORT'] ?? 4179);
const FILES = fileURLToPath(new URL('../../dist-samples/', import.meta.url));
const TOKEN = 'example-token-of-the-first-address';
const COOKIE = 'mergus=example';
const TYPES: Readonly<Record<string, string>> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.svg': 'image/svg+xml',
  '.json': 'application/json',
  '.woff2': 'font/woff2',
};
const manifest = JSON.parse(readFileSync(join(FILES, 'ceyx.ui_manifest.json'), 'utf8')) as Manifest;

/** What a test changes. */
interface Test {
  /** The server does not answer, as when its terminal is closed. */
  silent: boolean;
  /** Only a browser that exchanged the token gets an answer. */
  session: boolean;
  /** The token of the first address was used. */
  used: boolean;
  /** More than one environment. */
  many: boolean;
  /** The waits of an answer, in milliseconds. */
  slow: number;
  /** The path that fails, with an error of Mergus. */
  fails: string;
  /** The path that has nothing. */
  empty: string;
  /** How many incidents are open. */
  incidents: number;
  /** The time of the examples; empty is that of the clock. */
  now: string;
}
const START: Test = {
  silent: false,
  session: false,
  used: false,
  many: true,
  slow: 0,
  fails: '',
  empty: '',
  incidents: 1,
  now: '',
};
let test = { ...START };
/** What the page asked, for the tests to read. */
let asked: string[] = [];
let events: string[] = [];
const streams = new Set<ServerResponse>();

const json = (response: ServerResponse, status: number, body: unknown): void => {
  response.writeHead(status, {
    'Content-Type': status < 400 ? 'application/json' : 'application/problem+json',
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
    'Referrer-Policy': 'no-referrer',
  });
  response.end(body === undefined ? undefined : JSON.stringify(body));
};

async function text(request: IncomingMessage): Promise<string> {
  let body = '';
  for await (const part of request) body += String(part);
  return body;
}

/** The files of a piece: CON-20.9, under the path of the piece as its mount address. */
function piece(request: IncomingMessage, response: ServerResponse, path: string): void {
  const [, id = '', name = ''] = /^\/pieces\/mergus\/(\w+)\/(.+)$/.exec(path) ?? [];
  const found = manifest.pieces.find((one) => one.id === id);
  const font = name.startsWith('_host/') && !name.includes('..');
  const declared = found?.files.find((one) => one.path === name);
  const document = found?.document === name;
  const file = join(FILES, font ? name : `pieces/${name}`);
  const frame = request.headers['sec-fetch-dest'] === 'iframe';
  if ((declared === undefined && !font) || !existsSync(file) || (document && !frame)) {
    response.writeHead(404).end();
    return;
  }
  const mount = `http://${request.headers.host ?? ''}/pieces/mergus/${id}/`;
  const own = ['script-src', 'style-src', 'img-src', 'font-src'].map((one) => `${one} ${mount}`);
  const none = ['connect-src', 'worker-src', 'frame-src', 'object-src', 'base-uri', 'form-action'];
  response.writeHead(200, {
    'Content-Type': declared?.type ?? TYPES[extname(name)],
    'Content-Security-Policy': [
      'sandbox allow-scripts',
      "default-src 'none'",
      ...own,
      ...none.map((one) => `${one} 'none'`),
      "frame-ancestors 'self'",
    ].join('; '),
    'Cross-Origin-Resource-Policy': 'same-origin',
    'X-Content-Type-Options': 'nosniff',
    'Access-Control-Allow-Origin': 'null',
    'Cache-Control': 'no-store',
    'Referrer-Policy': 'no-referrer',
  });
  response.end(readFileSync(file));
}

const problem = (code: string, message: string, hint: string, location: string) => ({
  type: 'about:blank',
  title: message,
  status: 500,
  code,
  message,
  hint,
  location,
});

function stream(response: ServerResponse, after: string | null): void {
  response.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' });
  response.write(': open\n\n');
  const from = after === null ? events.length : Number(after);
  for (const [index, event] of events.entries()) {
    if (index + 1 > from) response.write(event);
  }
  streams.add(response);
  response.on('close', () => streams.delete(response));
}

async function api(request: IncomingMessage, response: ServerResponse, url: URL): Promise<void> {
  const path = url.pathname.slice('/api/v1'.length);
  const query = url.searchParams;
  const change = request.method !== 'GET';
  const origin = request.headers.origin;
  // Ceyx sends its signed statement in the place of the session of the mini-host (CON-22.3).
  const stated = request.headers['ceyx-statement'] !== undefined;
  const foreign = origin !== undefined && origin !== `http://${request.headers.host ?? ''}`;
  if (foreign || (change && !stated && request.headers['x-mergus-request'] === undefined)) {
    json(response, 403, undefined);
    return;
  }
  const body = change ? await text(request) : '';
  asked.push(`${request.method ?? ''} ${path}${url.search}${body === '' ? '' : ` ${body}`}`);
  if (path === '/session') {
    const { token } = JSON.parse(body) as { token?: string };
    if (token !== TOKEN || test.used) {
      json(response, 401, undefined);
      return;
    }
    test.used = true;
    response.setHeader('Set-Cookie', `${COOKIE}; HttpOnly; SameSite=Strict; Path=/`);
    json(response, 204, undefined);
    return;
  }
  if (test.session && !stated && request.headers.cookie !== COOKIE) {
    json(response, 401, undefined);
    return;
  }
  if (path === '/events') {
    const last = request.headers['last-event-id'];
    stream(response, query.get('after') ?? (last === undefined ? null : String(last)));
    return;
  }
  if (test.slow > 0) await new Promise((go) => setTimeout(go, test.slow));
  if (test.fails === path) {
    const [message, hint] = ['The runs could not be read', 'Close the program that has them open.'];
    json(response, 500, problem('MG-1402', message, hint, 'mergus/operations/operations.sqlite'));
    return;
  }
  const found = answers(path, query);
  // A list comes in pages (MG-REQ-1433.1), except the entries of the search.
  const answer = Array.isArray(found) && path !== '/search' ? paged(found, query) : found;
  if (answer === undefined) json(response, 404, problem('MG-1404', 'It is not here', '', path));
  else json(response, path.startsWith('/actions/') ? 202 : 200, answer);
}

/** A page of a list: `cursor` says where the next one starts, and the last page has none. */
function paged(all: readonly unknown[], query: URLSearchParams) {
  const from = Number(query.get('cursor') ?? 0);
  const next = from + Number(query.get('limit') ?? all.length);
  return { items: all.slice(from, next), ...(next < all.length ? { cursor: String(next) } : {}) };
}

function answers(path: string, query: URLSearchParams): unknown {
  if (test.empty === path) return path === '/status' ? { ...status(), problems: [] } : [];
  if (path === '/project') return project(test.many);
  if (path === '/status') return status();
  if (path === '/search') return search(query.get('text') ?? '');
  if (path === '/runs') {
    const state = query.get('state');
    return runs().filter((run) => state === null || run.state === state);
  }
  if (path.startsWith('/runs/')) return runs().find((run) => path.endsWith(run.run_id));
  if (path.startsWith('/actions/')) return { run_id: runs()[0]?.run_id };
  if (path === '/incidents') {
    return Array.from({ length: test.incidents }, () => lists['incidents']?.[0]);
  }
  if (path.startsWith('/tables/')) {
    return lists['tables']?.find((one) => one.reference.endsWith(path.slice(7)));
  }
  return lists[path.slice(1)];
}

/** Changes what the server does, or reads what it was asked. */
async function control(request: IncomingMessage, response: ServerResponse): Promise<void> {
  const change = JSON.parse(await text(request)) as Partial<Test> & {
    reset?: boolean;
    event?: string;
    end?: boolean;
  };
  const { reset, event, end, ...rest } = change;
  if (reset === true) {
    test = { ...START };
    asked = [];
    events = [];
  }
  test = { ...test, ...rest };
  setNow(test.now);
  if (event !== undefined) {
    const line = `id: ${events.length + 1}\nevent: ${event}\ndata: {}\n\n`;
    events.push(line);
    for (const one of streams) one.write(line);
  }
  if (end === true || test.silent) for (const one of streams) one.end();
  json(response, 200, { asked, streams: streams.size });
}

createServer((request, response) => {
  const url = new URL(request.url ?? '/', `http://127.0.0.1:${PORT}`);
  const path = url.pathname;
  if (path === '/test') void control(request, response);
  else if (test.silent) request.socket.destroy();
  else if (path.startsWith('/api/v1/')) void api(request, response, url);
  else if (path.startsWith('/pieces/')) piece(request, response, path);
  else {
    const name = path === '/' ? 'index.html' : path.slice(1);
    const file = join(FILES, name);
    if (name.includes('..') || !existsSync(file)) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, {
      'Content-Type': TYPES[extname(name)] ?? 'application/octet-stream',
      'Content-Security-Policy': POLICY,
      'X-Content-Type-Options': 'nosniff',
      'Referrer-Policy': 'no-referrer',
    });
    response.end(readFileSync(file));
  }
}).listen(PORT, '127.0.0.1');
