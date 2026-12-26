/** Whether the window has the width of a phone, for what CSS alone cannot change. */
import type { ReactiveController, ReactiveControllerHost } from 'lit';

export class Narrow implements ReactiveController {
  is = false;
  readonly #owner: ReactiveControllerHost;
  #query: MediaQueryList | undefined;

  constructor(owner: ReactiveControllerHost) {
    this.#owner = owner;
    owner.addController(this);
  }

  hostConnected(): void {
    const root = getComputedStyle(document.documentElement);
    const width = root.getPropertyValue('--breakpoint-medium');
    this.#query = window.matchMedia(`(width < ${width})`);
    this.#query.addEventListener('change', this.#change);
    this.#change();
  }

  hostDisconnected(): void {
    this.#query?.removeEventListener('change', this.#change);
  }

  readonly #change = (): void => {
    this.is = this.#query?.matches ?? false;
    this.#owner.requestUpdate();
  };
}
