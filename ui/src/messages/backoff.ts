/** The waits between two attempts (MG-REQ-1457.7): 1 second at first and 30 at most. */
export class Backoff {
  #wait = 0;

  /** The next wait, in milliseconds. */
  next(): number {
    this.#wait = Math.min(30_000, this.#wait === 0 ? 1000 : this.#wait * 2);
    return this.#wait;
  }

  /** An attempt worked: the next wait is the first one again. */
  worked(): void {
    this.#wait = 0;
  }
}
