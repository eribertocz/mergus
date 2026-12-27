/** One part of a screen and the data it shows, in its five states (MG-REQ-1442.4). */
import type { ReactiveController, ReactiveControllerHost } from 'lit';
import { Backoff } from '../messages/backoff';
import { type Problem, problemOf } from './api';
import { type Host, Refused } from './host';

/** The screen a part is in. */
type Owner = ReactiveControllerHost & { readonly host: Host };

/**
 * Reads the data of a part with `read`, and draws the part again when it changes. When Mergus is
 * not reached, a part that has data keeps it and says since when it is old, and tries again by
 * itself until it is reached.
 */
export class Part<T> implements ReactiveController {
  data: T | undefined;
  problem: Problem | undefined;
  /** Since when the data may be old; `undefined` while they are not. */
  since: Date | undefined;
  readonly #owner: Owner;
  readonly #read: (signal: AbortSignal) => Promise<T>;
  readonly #backoff = new Backoff();
  #reached = new Date();
  /** Whether what failed may work now. */
  #passes = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #running: AbortController | undefined;
  #leave: (() => void) | undefined;

  constructor(owner: Owner, read: (signal: AbortSignal) => Promise<T>) {
    this.#owner = owner;
    this.#read = read;
    owner.addController(this);
  }

  /** Whether it has nothing to show yet. */
  get busy(): boolean {
    return this.data === undefined && this.problem === undefined;
  }

  hostConnected(): void {
    this.#leave = this.#owner.host.on('shown', (shown) => {
      if (shown && this.#passes) void this.load();
    });
    void this.load();
  }

  hostDisconnected(): void {
    this.#leave?.();
    this.#stop();
  }

  #stop(): void {
    clearTimeout(this.#timer);
    this.#running?.abort();
  }

  /** Reads again. With `anew`, what is shown is of something else, and goes first. */
  async load(anew = false): Promise<void> {
    this.#stop();
    const own = new AbortController();
    this.#running = own;
    if (anew || this.problem !== undefined) {
      this.data = undefined;
      this.problem = undefined;
      this.since = undefined;
      this.#owner.requestUpdate();
    }
    try {
      const data = await this.#read(own.signal);
      if (own.signal.aborted) return;
      this.data = data;
      this.since = undefined;
      this.#reached = new Date();
      this.#passes = false;
      this.#backoff.worked();
    } catch (error) {
      if (own.signal.aborted) return;
      this.#failed(error);
    }
    this.#owner.requestUpdate();
  }

  #failed(error: unknown): void {
    this.#passes = error instanceof Refused && error.passes;
    if (this.#passes && this.data !== undefined) {
      this.since ??= this.#reached;
      this.#timer = setTimeout(() => {
        if (this.#owner.host.shown) void this.load();
      }, this.#backoff.next());
      return;
    }
    this.data = undefined;
    this.problem = problemOf(error);
  }
}
