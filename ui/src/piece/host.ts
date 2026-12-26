/**
 * The side of a piece of its channel (MG-REQ-1441, MG-REQ-1457): all it can ask of its host. The
 * piece has no network, keeps nothing in the browser and does not see the page around it.
 */
import {
  type Ask,
  checkMessage,
  type FromHost,
  type FromPiece,
  type HostError,
  type Level,
  type Message,
  OPEN_LIMIT,
  type Question,
  type Start,
  write,
} from '../messages/messages';
import { formatRoute, parseRoute, type Route, ROUTE_LIMIT } from '../messages/route';

export type Answer = FromHost['answer'];

/** A request that got no answer: its host refused it, or did not reach Mergus. */
export class Refused extends Error {
  readonly error: HostError;

  constructor(error: HostError) {
    super(error.message);
    this.error = error;
  }

  /** Whether another attempt can work without a change. */
  get passes(): boolean {
    return ['unavailable', 'timeout'].includes(this.error.class);
  }
}

interface Waiting {
  readonly done: (answer: Answer) => void;
  readonly failed: (error: Error) => void;
  readonly part?: (body: string) => void;
}

export interface Changes {
  route: Route;
  look: Pick<Start, 'theme' | 'density' | 'tokens'>;
  shown: boolean;
}

export class Host {
  /** What the host said when it opened the piece. */
  readonly start: Start;
  /** Whether something is not saved: the host asks before it is lost (MG-REQ-1457.2). */
  unsaved: () => boolean = () => false;
  /** The messages of the host that were refused. */
  refused = 0;
  readonly #port: MessagePort;
  readonly #waiting = new Map<string, Waiting>();
  readonly #queue: (() => void)[] = [];
  readonly #listeners = new Map<keyof Changes, Set<(value: never) => void>>();
  #open = 0;
  #next = 0;
  #route: Route;
  #shown = true;

  constructor(port: MessagePort, start: Start) {
    this.#port = port;
    this.start = start;
    this.#route = parseRoute(start.route);
    port.onmessage = ({ data }: MessageEvent<unknown>) => {
      this.#receive(data);
    };
  }

  /** What is shown now. */
  get route(): Route {
    return this.#route;
  }

  get shown(): boolean {
    return this.#shown;
  }

  /** Whether the person may do what `permission` allows (MG-REQ-1440.2). */
  may(permission: 'view' | 'operate' | 'change' | 'promote'): boolean {
    return this.start.permissions.includes(permission);
  }

  /** Calls `listener` at each change that the host makes, until what it returns is called. */
  on<Name extends keyof Changes>(name: Name, listener: (value: Changes[Name]) => void): () => void {
    const listeners = this.#listeners.get(name) ?? new Set();
    this.#listeners.set(name, listeners);
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }

  /** The piece has drawn. */
  ready(): void {
    this.#send('ready', {});
  }

  /** Shows another route, and tells the host, whose address follows. */
  go(change: Partial<Route>): void {
    const next = { ...this.#route, ...change };
    const text = formatRoute(next);
    if (text === formatRoute(this.#route)) return;
    if (text.length > ROUTE_LIMIT) throw new Error('the route is too long');
    this.#route = next;
    this.#send('route', { route: text });
    this.#tell('route', next);
  }

  title(title: string): void {
    this.#send('title', { title: title.slice(0, 80) });
  }

  open(reference: string): void {
    this.#send('open', { reference });
  }

  notice(level: Level, text: string): void {
    this.#send('notice', { level, text: text.slice(0, 200) });
  }

  size(height: number): void {
    this.#send('size', { height: Math.min(100_000, Math.ceil(height)) });
  }

  key({ key, ctrlKey: ctrl, altKey: alt, shiftKey: shift, metaKey: meta }: KeyboardEvent): void {
    this.#send('key', { key, ctrl, alt, shift, meta });
  }

  /** Asks the person, in the place of the host. */
  async confirm(question: Question): Promise<boolean> {
    const id = this.#send('confirm', question);
    const answer = await new Promise<Answer>((done, failed) => {
      this.#waiting.set(id, { done, failed });
    });
    return answer.confirmed ?? false;
  }

  /**
   * Asks Mergus. With `part` the answer is a stream, whose parts it gets, and it ends without a
   * body. A request over the most a host takes at once waits for another to end.
   */
  async request(ask: Ask, part?: (body: string) => void, signal?: AbortSignal): Promise<Answer> {
    if (this.#open >= OPEN_LIMIT) await new Promise<void>((go) => this.#queue.push(go));
    else this.#open += 1;
    try {
      signal?.throwIfAborted();
      return await new Promise<Answer>((done, failed) => {
        const id = this.#send('request', ask);
        this.#waiting.set(id, { done, failed, ...(part === undefined ? {} : { part }) });
        signal?.addEventListener('abort', () => {
          if (!this.#waiting.delete(id)) return;
          this.#send('cancel', {}, id);
          failed(signal.reason as Error);
        });
      });
    } finally {
      const next = this.#queue.shift();
      if (next === undefined) this.#open -= 1;
      else next();
    }
  }

  #send<Kind extends keyof FromPiece>(kind: Kind, body: FromPiece[Kind], reply?: string): string {
    this.#next += 1;
    const id = `p${this.#next}`;
    this.#port.postMessage(write<FromPiece>(id, kind, body, reply));
    return id;
  }

  #tell<Name extends keyof Changes>(name: Name, value: Changes[Name]): void {
    for (const listener of this.#listeners.get(name) ?? []) listener(value as never);
  }

  #receive(data: unknown): void {
    if (checkMessage(data).length > 0) {
      this.refused += 1;
      return;
    }
    const message = data as Message<FromHost>;
    const waiting = this.#waiting.get(message.reply_to ?? '');
    const last = (): void => {
      this.#waiting.delete(message.reply_to ?? '');
    };
    switch (message.kind) {
      case 'route':
        this.#route = parseRoute(message.body.route);
        this.#tell('route', this.#route);
        return;
      case 'theme':
        this.#tell('look', message.body);
        return;
      case 'shown':
      case 'hidden':
        this.#shown = message.kind === 'shown';
        this.#tell('shown', this.#shown);
        return;
      case 'leaving':
        this.#send('leaving', { unsaved: this.unsaved() }, message.id);
        return;
      case 'answer':
        last();
        waiting?.done(message.body);
        return;
      case 'part':
        waiting?.part?.(message.body.body);
        return;
      case 'end':
        last();
        waiting?.done({});
        return;
      case 'failed':
        last();
        waiting?.failed(new Refused(message.body.error));
        return;
      default:
        // A second `start`, or a kind that only a piece sends.
        this.refused += 1;
    }
  }
}

/** Waits for the host of this page to open the channel, and for its `start`. */
export function connect(): Promise<Host> {
  return new Promise((resolve) => {
    const opened = (event: MessageEvent<unknown>): void => {
      const [port] = event.ports;
      if (event.source !== window.parent || port === undefined) return;
      window.removeEventListener('message', opened);
      port.onmessage = ({ data }: MessageEvent<unknown>) => {
        const first = data as Message<FromHost>;
        if (checkMessage(data).length > 0 || first.kind !== 'start') return;
        resolve(new Host(port, first.body));
      };
    };
    window.addEventListener('message', opened);
  });
}
