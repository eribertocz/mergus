/** Long calculations of a piece, which has no worker (MG-REQ-1457.6). */

/** The most time a part of a calculation holds the page: well under the 50 ms of the rule. */
const HOLD = 16;

/** Lets the page answer the person, then goes on. */
const rest = (): Promise<void> =>
  new Promise((go) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      go();
    };
    port2.postMessage(null);
  });

/** Calls `work` with each of `items`, and lets the page answer between them when it takes long. */
export async function inParts<T>(
  items: Iterable<T>,
  work: (item: T) => void,
  signal?: AbortSignal,
): Promise<void> {
  let from = performance.now();
  for (const item of items) {
    work(item);
    if (performance.now() - from < HOLD) continue;
    await rest();
    signal?.throwIfAborted();
    from = performance.now();
  }
}
