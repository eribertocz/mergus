/**
 * The live events of the project (MG-REQ-1432), in one stream for the whole page: a browser
 * allows few connections to a server. The frame and every piece listen to it.
 */
import { Backoff } from '../messages/backoff';
import { EventReader, type LiveEvent } from '../messages/events';

/** Its path in the API. */
export const EVENTS = '/events';
/** The most time without a byte: the server sends at least a comment every 15 seconds. */
const SILENCE = 30_000;
/** The events that are kept for who listens again after one of them. */
const KEPT = 1000;

export interface Listener {
  /** The stream is open: what is read from now on misses no event. */
  readonly opened?: () => void;
  readonly heard: (event: LiveEvent) => void;
}

/** Calls a listener: its failure is of the page, not of the stream nor of the others. */
function alone(call: () => void): void {
  try {
    call();
  } catch (error) {
    reportError(error);
  }
}

export class Events {
  readonly #api: string;
  readonly #reached: (reached: boolean, status?: number) => void;
  readonly #backoff = new Backoff();
  readonly #listeners = new Set<Listener>();
  #kept: LiveEvent[] = [];
  #last = '';
  #running: AbortController | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;

  /** `reached` hears whether the server answered, and how. */
  constructor(api: string, reached: (reached: boolean, status?: number) => void) {
    this.#api = api;
    this.#reached = reached;
  }

  /**
   * Gives `listener` each event from now on or, with `after`, from the one that follows it. When
   * that one is not kept, `resync` says that everything is read again. It returns how to stop.
   */
  listen(listener: Listener, after = ''): () => void {
    this.#listeners.add(listener);
    if (after !== '') {
      const place = this.#kept.findIndex(({ id }) => id === after);
      const missed =
        place < 0 ? [{ id: this.#last, name: 'resync', data: '{}' }] : this.#kept.slice(place + 1);
      for (const event of missed) listener.heard(event);
    }
    if (this.#running === undefined) void this.#open();
    return () => {
      this.#listeners.delete(listener);
    };
  }

  /** Opens the stream that ended because there was no session, now that there is one. */
  resume(): void {
    if (this.#listeners.size > 0 && this.#running === undefined) void this.#open();
  }

  /** Closes the stream, until someone listens again. */
  stop(): void {
    clearTimeout(this.#timer);
    this.#running?.abort();
    this.#running = undefined;
  }

  /** Opens the stream after the last event that came, and again each time it ends. */
  async #open(): Promise<void> {
    const own = new AbortController();
    this.#running = own;
    let silence: ReturnType<typeof setTimeout> | undefined;
    const late = new AbortController();
    const heard = (): void => {
      clearTimeout(silence);
      silence = setTimeout(() => {
        late.abort();
      }, SILENCE);
    };
    heard();
    let known = true;
    try {
      const query = this.#last === '' ? '' : `?${new URLSearchParams({ after: this.#last })}`;
      const answer = await fetch(`${this.#api}${EVENTS}${query}`, {
        signal: AbortSignal.any([own.signal, late.signal]),
        redirect: 'error',
        cache: 'no-store',
      });
      this.#reached(true, answer.status);
      known = answer.status !== 401;
      if (answer.ok) {
        for (const { opened } of this.#listeners) alone(() => opened?.());
        await this.#read(answer, heard);
      }
    } catch {
      if (!own.signal.aborted) this.#reached(false);
    }
    clearTimeout(silence);
    // Without a session there is nothing to wait for: the page asks for a new address.
    if (own.signal.aborted) return;
    if (!known) {
      this.#running = undefined;
      return;
    }
    this.#timer = setTimeout(() => void this.#open(), this.#backoff.next());
  }

  async #read(answer: Response, heard: () => void): Promise<void> {
    const stream = answer.body?.pipeThrough(new TextDecoderStream()).getReader();
    const reader = new EventReader();
    for (;;) {
      const read = await stream?.read();
      if (read?.done !== false) return;
      heard();
      this.#backoff.worked();
      for (const event of reader.read(read.value)) this.#tell(event);
    }
  }

  #tell(event: LiveEvent): void {
    if (event.id !== '') {
      this.#last = event.id;
      this.#kept = [...this.#kept, event].slice(-KEPT);
    }
    for (const { heard } of this.#listeners) {
      alone(() => {
        heard(event);
      });
    }
  }
}
