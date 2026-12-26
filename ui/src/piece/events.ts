/** The live events of the project, in the one stream of a piece (MG-REQ-1457.7). */
import { Backoff } from '../messages/backoff';
import type { Host } from './host';

export interface LiveEvent {
  readonly id: string;
  /** Its name; `resync` says that events were lost, and that everything is read again. */
  readonly name: string;
  readonly data: string;
}

/** Reads Server-Sent Events from text that comes in parts. */
export class EventReader {
  #rest = '';

  read(part: string): LiveEvent[] {
    const blocks = (this.#rest + part).replace(/\r\n|\r(?!$)/g, '\n').split('\n\n');
    this.#rest = blocks.pop() ?? '';
    return blocks.flatMap((block) => {
      const fields: Record<string, string[]> = {};
      for (const line of block.split('\n')) {
        const [, name = '', value = ''] = /^([^:]*):? ?(.*)$/.exec(line) ?? [];
        // A line that starts with a colon only keeps the stream open.
        if (name !== '') (fields[name] ??= []).push(value);
      }
      const { id = [''], event = ['message'], data } = fields;
      if (data === undefined) return [];
      return [{ id: id.at(-1) ?? '', name: event.at(-1) ?? '', data: data.join('\n') }];
    });
  }
}

/**
 * Calls `heard` with each event while the piece is seen. The stream may end at any time: it is
 * opened again after the last event that came, so none is lost and none comes twice.
 */
export function follow(host: Host, path: string, heard: (event: LiveEvent) => void): () => void {
  const backoff = new Backoff();
  let last = '';
  let stop: AbortController | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const open = async (): Promise<void> => {
    clearTimeout(timer);
    const own = new AbortController();
    stop = own;
    const reader = new EventReader();
    const query = last === '' ? [] : [{ name: 'after', value: last }];
    try {
      await host.request(
        { method: 'GET', path, query },
        (part) => {
          backoff.worked();
          for (const event of reader.read(part)) {
            if (event.id !== '') last = event.id;
            heard(event);
          }
        },
        own.signal,
      );
    } catch {
      // It ended before its time, which is no different from an end.
    }
    if (!own.signal.aborted && host.shown) timer = setTimeout(() => void open(), backoff.next());
  };
  const close = (): void => {
    clearTimeout(timer);
    stop?.abort();
  };
  const leave = host.on('shown', (shown) => {
    close();
    if (shown) void open();
  });
  void open();
  return () => {
    leave();
    close();
  };
}
