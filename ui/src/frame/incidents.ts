/** How many incidents are open, for the navigation (MG-REQ-1421.4). */
import type { Session } from './session';

/** After these events of the project the number may be another one. */
const EVENTS = ['incident', 'published', 'resync'];

export class Incidents {
  /** `undefined` while it is not known: a number that may be wrong is not shown. */
  open: number | undefined;
  readonly #session: Session;
  readonly #changed: () => void;
  #environment: string | undefined;
  #leave: (() => void) | undefined;
  #running: AbortController | undefined;

  /** `changed` hears that `open` is another one. */
  constructor(session: Session, changed: () => void) {
    this.#session = session;
    this.#changed = changed;
  }

  /** Counts those of `environment`, now and after each event that may change them. */
  follow(environment: string): void {
    if (this.#environment === environment) return;
    this.#environment = environment;
    void this.#read(environment);
    const again = (): void => void this.#read(this.#environment ?? '');
    this.#leave ??= this.#session.events.listen({
      opened: again,
      heard: ({ name }) => {
        if (EVENTS.includes(name)) again();
      },
    });
  }

  stop(): void {
    this.#leave?.();
    this.#leave = undefined;
    this.#environment = undefined;
    this.#running?.abort();
  }

  async #read(environment: string): Promise<void> {
    this.#running?.abort();
    const own = new AbortController();
    this.#running = own;
    let open: number | undefined;
    try {
      open = await this.#session.incidents(environment, own.signal);
    } catch {
      open = undefined;
    }
    if (own.signal.aborted || open === this.open) return;
    this.open = open;
    this.#changed();
  }
}
