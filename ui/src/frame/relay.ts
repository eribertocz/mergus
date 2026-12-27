/**
 * Sends to the API what a piece asks for (MG-REQ-1456.3), after checking it as CON-22.8 says:
 * a piece reaches only the paths, the methods and the names that its manifest declares.
 */
import { type LiveEvent, written } from '../messages/events';
import { type Ask, MESSAGE_LIMIT, size } from '../messages/messages';
import { matches } from '../messages/route';
import type { Code } from './errors';
import { EVENTS, type Events } from './events';
import type { BackendPath } from './manifest';

/** The most time without an answer, or without a byte of a stream. */
const SILENCE = 30_000;
/** What one part of a stream carries: its JSON text, six bytes for a character at most, fits. */
const PART = Math.floor((MESSAGE_LIMIT - 1024) / 6);

/** What a piece gets for a request. */
export interface Receiver {
  answer(body: { status: number; content_type: string; body: string }): void;
  part(body: string): void;
  end(): void;
  failed(code: Code): void;
}

/** Whether a segment of a path goes to another place than the one it names. */
function leaves(path: string): boolean {
  if (!path.startsWith('/') || path.startsWith('//') || /[?#\\]/.test(path)) return true;
  if (/%2f/i.test(path)) return true;
  let plain: string;
  try {
    plain = decodeURIComponent(path);
  } catch {
    return true;
  }

  if (/[\\\u0000-\u001f\u007f-\u009f]/.test(plain)) return true;
  return plain.split('/').some((part) => part === '.' || part === '..');
}

export class Relay {
  readonly #base: string;
  readonly #paths: readonly BackendPath[];
  readonly #events: Events;
  readonly #reached: (reached: boolean, status?: number) => void;

  /** `reached` hears whether the server answered each request, and how. */
  constructor(
    base: string,
    paths: readonly BackendPath[],
    events: Events,
    reached: (reached: boolean, status?: number) => void,
  ) {
    this.#base = base;
    this.#paths = paths;
    this.#events = events;
    this.#reached = reached;
  }

  /** The declared path that `ask` is for. */
  find(ask: Ask): BackendPath | undefined {
    if (leaves(ask.path)) return undefined;
    return this.#paths.find(
      ({ template, methods, query = [] }) =>
        matches(template, ask.path) &&
        methods.includes(ask.method) &&
        (ask.query ?? []).every(({ name }) => query.includes(name)),
    );
  }

  /** Sends `ask` and gives `to` what comes, until `cancel` stops it. */
  async send(ask: Ask, to: Receiver, cancel: AbortSignal): Promise<void> {
    const path = this.find(ask);
    if (path === undefined) {
      to.failed('CYX_HOST_REQUEST_REFUSED');
      return;
    }
    if (path.template === EVENTS) {
      this.#live(ask, to, cancel);
      return;
    }
    const late = new AbortController();
    let timer = setTimeout(() => {
      late.abort();
    }, SILENCE);
    const heard = (): void => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        late.abort();
      }, SILENCE);
    };
    try {
      const response = await this.#fetch(ask, AbortSignal.any([cancel, late.signal]));
      if (path.stream === true && response.ok) await stream(response, to, heard);
      else await whole(response, to);
    } catch {
      if (cancel.aborted) return;
      this.#reached(false);
      to.failed(late.signal.aborted ? 'CYX_HOST_MODULE_TIMEOUT' : 'CYX_HOST_MODULE_UNAVAILABLE');
    } finally {
      clearTimeout(timer);
    }
  }

  /** The events of the project come to every piece from the one stream of the page. */
  #live(ask: Ask, to: Receiver, cancel: AbortSignal): void {
    if (cancel.aborted) return;
    const after = ask.query?.find(({ name }) => name === 'after')?.value ?? '';
    const heard = (event: LiveEvent): void => {
      parts(written(event), to);
    };
    cancel.addEventListener('abort', this.#events.listen({ heard }, after), { once: true });
  }

  async #fetch(ask: Ask, signal: AbortSignal): Promise<Response> {
    const values = new URLSearchParams((ask.query ?? []).map(({ name, value }) => [name, value]));
    const query = values.size === 0 ? '' : `?${values.toString()}`;
    const headers = new Headers();
    if (ask.content_type !== undefined) headers.set('Content-Type', ask.content_type);
    // MG-REQ-1431.4: a request that changes something says that this page made it.
    if (ask.method !== 'GET') headers.set('X-Mergus-Request', '1');
    const response = await fetch(`${this.#base}${ask.path}${query}`, {
      method: ask.method,
      headers,
      signal,
      redirect: 'error',
      cache: 'no-store',
      ...(ask.body === undefined ? {} : { body: ask.body }),
    });
    this.#reached(true, response.status);
    return response;
  }
}

function parts(text: string, to: Receiver): void {
  for (let start = 0; start < text.length; start += PART) {
    to.part(text.slice(start, start + PART));
  }
}

async function whole(response: Response, to: Receiver): Promise<void> {
  const body = await response.text();
  const answer = {
    status: response.status,
    content_type: response.headers.get('Content-Type') ?? 'application/octet-stream',
    body,
  };
  // The rest of the message has a place of its own in the limit.
  if ((size(answer) ?? 0) > MESSAGE_LIMIT - 1024) to.failed('CYX_HOST_REQUEST_TOO_LARGE');
  else to.answer(answer);
}

async function stream(response: Response, to: Receiver, heard: () => void): Promise<void> {
  const reader = response.body?.pipeThrough(new TextDecoderStream()).getReader();
  for (;;) {
    const read = await reader?.read();
    if (read?.done !== false) break;
    heard();
    parts(read.value, to);
  }
  to.end();
}
