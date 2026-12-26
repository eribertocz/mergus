/** The live events of the project, in the one stream of a piece (MG-REQ-1457.7). */
import { Backoff } from '../messages/backoff';
import { EventReader, type LiveEvent } from '../messages/events';
import type { Host } from './host';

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
