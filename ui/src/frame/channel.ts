/** The side of the host of the channel of one piece (MG-REQ-1441, CON-22). */
import {
  type Ask,
  checkMessage,
  type FromHost,
  type FromPiece,
  type Key,
  type Level,
  type Message,
  MESSAGE_LIMIT,
  OPEN_LIMIT,
  type Question,
  size,
  type Start,
  write,
} from '../messages/messages';
import { parseReference } from '../messages/reference';
import { type Code, hostError } from './errors';
import type { Relay } from './relay';

/** What the frame does when a piece asks. */
export interface Hooks {
  ready(): void;
  route(route: string): void;
  title(title: string): void;
  open(reference: string): void;
  notice(level: Level, text: string): void;
  confirm(question: Question): Promise<boolean>;
  size(height: number): void;
  key(key: Key): void;
  /** The piece was refused too often, and its channel is closed. */
  stopped(): void;
}

/** How long a piece has to say whether something is not saved (CON-22.7). */
const LEAVING = 1000;
const MINUTE = 60_000;
/** The refusals within a minute that stop a piece (MG-REQ-1441.3). */
const REFUSALS = 10;
const MESSAGES_PER_SECOND = 50;
const NOTICES_PER_MINUTE = 6;

/** Counts what happens within the last `time`. */
class Rate {
  readonly #time: number;
  #marks: number[] = [];

  constructor(time: number) {
    this.#time = time;
  }

  add(): number {
    const now = performance.now();
    this.#marks = [...this.#marks.filter((mark) => now - mark < this.#time), now];
    return this.#marks.length;
  }
}

type Heard = Message<FromPiece>;

export class Channel {
  readonly #port: MessagePort;
  readonly #relay: Relay;
  readonly #hooks: Hooks;
  readonly #open = new Map<string, { cancel: AbortController; stream: boolean }>();
  readonly #messages = new Rate(1000);
  readonly #notices = new Rate(MINUTE);
  readonly #refusals = new Rate(MINUTE);
  #next = 0;
  #asking = false;
  #leaving: { id: string; told: (unsaved: boolean) => void } | undefined;

  constructor(port: MessagePort, relay: Relay, hooks: Hooks, start: Start) {
    this.#port = port;
    this.#relay = relay;
    this.#hooks = hooks;
    port.onmessage = ({ data }: MessageEvent<unknown>) => {
      this.#receive(data);
    };
    port.onmessageerror = () => {
      this.#refuse('unknown', 'CYX_HOST_MESSAGE_REFUSED');
    };
    this.send('start', start);
  }

  send<Kind extends keyof FromHost>(kind: Kind, body: FromHost[Kind], replyTo?: string): string {
    this.#next += 1;
    const id = `h${this.#next}`;
    this.#port.postMessage(write<FromHost>(id, kind, body, replyTo));
    return id;
  }

  /** Tells the piece whether it is seen. A stream ends when it is not (CON-22.4). */
  show(shown: boolean): void {
    this.send(shown ? 'shown' : 'hidden', {});
    if (shown) return;
    for (const [id, { cancel, stream }] of this.#open) {
      if (!stream) continue;
      cancel.abort();
      this.#open.delete(id);
      this.send('end', {}, id);
    }
  }

  /** Whether the piece has something that is not saved. One that does not say it has not. */
  leave(): Promise<boolean> {
    this.#leaving?.told(false);
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        told(false);
      }, LEAVING);
      const told = (unsaved: boolean): void => {
        clearTimeout(timer);
        this.#leaving = undefined;
        resolve(unsaved);
      };
      this.#leaving = { id: this.send('leaving', {}), told };
    });
  }

  close(): void {
    for (const { cancel } of this.#open.values()) cancel.abort();
    this.#open.clear();
    this.#leaving?.told(false);
    this.#port.close();
  }

  #refuse(id: string, code: Code, found: Parameters<typeof hostError>[1] = []): void {
    this.send('failed', { error: hostError(code, found) }, id);
    if (this.#refusals.add() < REFUSALS) return;
    this.close();
    this.#hooks.stopped();
  }

  #receive(data: unknown): void {
    const given = (data as { id?: unknown } | null | undefined)?.id;
    const id = typeof given === 'string' && /^[^]{1,64}$/u.test(given) ? given : 'unknown';
    if (this.#messages.add() > MESSAGES_PER_SECOND) {
      this.#refuse(id, 'CYX_HOST_TOO_MANY_MESSAGES');
      return;
    }
    const bytes = size(data);
    if (bytes !== undefined && bytes > MESSAGE_LIMIT) {
      this.#refuse(id, 'CYX_HOST_REQUEST_TOO_LARGE');
      return;
    }
    // What is no JSON, such as a number without end, is not the text it would be sent as.
    const found =
      bytes === undefined
        ? [{ code: 'CYX_CON_VALUE_INVALID', pointer: '' } as const]
        : checkMessage(data);
    if (found.length > 0) this.#refuse(id, 'CYX_HOST_MESSAGE_REFUSED', found);
    else this.#act(data as Heard);
  }

  #act(message: Heard): void {
    switch (message.kind) {
      case 'ready':
        this.#hooks.ready();
        return;
      case 'route':
        this.#hooks.route(message.body.route);
        return;
      case 'title':
        this.#hooks.title(message.body.title);
        return;
      case 'size':
        this.#hooks.size(message.body.height);
        return;
      case 'key':
        this.#hooks.key(message.body);
        return;
      case 'request':
        this.#request(message.id, message.body);
        return;
      case 'cancel':
        this.#open.get(message.reply_to ?? '')?.cancel.abort();
        this.#open.delete(message.reply_to ?? '');
        return;
      case 'open':
        if (parseReference(message.body.reference) === undefined) {
          this.#refuse(message.id, 'CYX_HOST_REFERENCE_INVALID');
        } else this.#hooks.open(message.body.reference);
        return;
      case 'notice':
        if (this.#notices.add() > NOTICES_PER_MINUTE) {
          this.#refuse(message.id, 'CYX_HOST_TOO_MANY_MESSAGES');
        } else this.#hooks.notice(message.body.level, message.body.text);
        return;
      case 'confirm':
        void this.#confirm(message.id, message.body);
        return;
      case 'leaving':
        if (this.#leaving !== undefined && message.reply_to === this.#leaving.id) {
          this.#leaving.told(message.body.unsaved ?? false);
        } else this.#unknown(message.id, '/reply_to');
        return;
      default:
        // A kind that only a host sends.
        this.#unknown((message as Heard).id, '/kind');
    }
  }

  #unknown(id: string, pointer: string): void {
    this.#refuse(id, 'CYX_HOST_MESSAGE_REFUSED', [{ code: 'CYX_CON_VALUE_INVALID', pointer }]);
  }

  #request(id: string, ask: Ask): void {
    if (this.#open.has(id)) {
      this.#unknown(id, '/id');
      return;
    }
    if (this.#open.size >= OPEN_LIMIT) {
      this.#refuse(id, 'CYX_HOST_TOO_MANY_MESSAGES');
      return;
    }
    const path = this.#relay.find(ask);
    if (path === undefined) {
      this.#refuse(id, 'CYX_HOST_REQUEST_REFUSED');
      return;
    }
    const cancel = new AbortController();
    this.#open.set(id, { cancel, stream: path.stream ?? false });
    const last = <Kind extends 'answer' | 'end' | 'failed'>(kind: Kind, body: FromHost[Kind]) => {
      if (this.#open.delete(id)) this.send(kind, body, id);
    };
    const to = {
      answer: (body: FromHost['answer']) => {
        last('answer', body);
      },
      part: (body: string) => {
        if (this.#open.has(id)) this.send('part', { body }, id);
      },
      end: () => {
        last('end', {});
      },
      failed: (code: Code) => {
        last('failed', { error: hostError(code) });
      },
    };
    void this.#relay.send(ask, to, cancel.signal);
  }

  async #confirm(id: string, question: Question): Promise<void> {
    if (this.#asking) {
      this.#refuse(id, 'CYX_HOST_MESSAGE_REFUSED');
      return;
    }
    this.#asking = true;
    const confirmed = await this.#hooks.confirm(question);
    this.#asking = false;
    this.send('answer', { confirmed }, id);
  }
}
