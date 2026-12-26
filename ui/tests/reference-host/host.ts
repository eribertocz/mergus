/**
 * The page of the reference host (MG-REQ-1402): a host made only from the contracts of Ceyx, with
 * nothing of the mini-host. It mounts one piece, checks each message in both directions, and
 * keeps all of them for the tests.
 */
import { message as valid } from './checks.js';

interface Message {
  readonly id: string;
  readonly kind: string;
  readonly body: Record<string, unknown>;
  readonly reply_to?: string;
}
interface Mounted {
  readonly address: string;
  readonly document: string;
  readonly start: Record<string, unknown>;
}

const heard: Message[] = [];
const faults: unknown[] = [];
let port: MessagePort | undefined;
let next = 0;
/** What the person answers to a question. */
let answer = true;

function say(kind: string, body: unknown, reply?: string): string {
  next += 1;
  const id = `r${next}`;
  const message = {
    contract: 'ceyx.ui_message',
    contract_version: '1.0.0',
    id,
    kind,
    body,
    ...(reply === undefined ? {} : { reply_to: reply }),
  };
  if (!valid(message)) faults.push({ from: 'host', kind, errors: valid.errors });
  port?.postMessage(message);
  return id;
}

async function relay({ id, body }: Message): Promise<void> {
  const response = await fetch('/relay', { method: 'POST', body: JSON.stringify(body) });
  const type = response.headers.get('Content-Type') ?? '';
  if (response.status === 421) {
    say('failed', { error: (await response.json()) as unknown }, id);
  } else if (type.startsWith('text/event-stream')) {
    const reader = response.body?.pipeThrough(new TextDecoderStream()).getReader();
    for (let part = await reader?.read(); part?.done === false; part = await reader?.read()) {
      say('part', { body: part.value }, id);
    }
    say('end', {}, id);
  } else {
    say('answer', { status: response.status, content_type: type, body: await response.text() }, id);
  }
}

function hear({ data }: MessageEvent<Message>): void {
  if (!valid(data)) faults.push({ from: 'piece', data, errors: valid.errors });
  heard.push(data);
  if (data.kind === 'request') void relay(data);
  if (data.kind === 'confirm') say('answer', { confirmed: answer }, data.id);
}

/** Mounts a piece at a new address, and waits until it says `ready`. */
async function mount(piece: string, change: Record<string, unknown> = {}): Promise<void> {
  const response = await fetch(`/mount?piece=${piece}`, { method: 'POST' });
  const { address, document: page, start } = (await response.json()) as Mounted;
  const frame = document.createElement('iframe');
  frame.setAttribute('sandbox', 'allow-scripts');
  frame.title = piece;
  frame.lang = 'es';
  frame.src = `${address}${page}`;
  port?.close();
  heard.length = 0;
  document.querySelector('main')?.replaceChildren(frame);
  await new Promise((loaded) => {
    frame.addEventListener('load', loaded, { once: true });
  });
  const channel = new MessageChannel();
  port = channel.port1;
  port.onmessage = hear;
  frame.contentWindow?.postMessage(null, '*', [channel.port2]);
  say('start', { ...start, ...change });
  await new Promise<void>((ready, failed) => {
    const from = performance.now();
    const look = setInterval(() => {
      if (heard.some(({ kind }) => kind === 'ready')) {
        clearInterval(look);
        ready();
      } else if (performance.now() - from > 5000) {
        clearInterval(look);
        failed(new Error('the piece was not ready within 5 seconds'));
      }
    }, 5);
  });
}

Object.assign(window, {
  reference: {
    heard,
    faults,
    mount,
    say,
    answers: (yes: boolean) => {
      answer = yes;
    },
  },
});
