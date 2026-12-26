/** What every component shares. */
import { css, LitElement } from 'lit';
import { onLanguage } from '../text/messages';

/**
 * The style of every component: the ring of the focus, and no motion when the system asks for
 * less (MG-REQ-1455.4). All motion uses the tokens of time and curve, and only of opacity,
 * position and scale (MG-REQ-1481).
 */
export const base = css`
  :host {
    box-sizing: border-box;
    display: block;
    font: var(--font-size-text);
    color: var(--color-text);
    /* The least height of what a person presses: more for a finger than for a pointer. */
    --mg-control: var(--space-32);
  }
  @media (pointer: coarse) {
    :host {
      --mg-control: var(--row-comfortable);
    }
  }
  :host([hidden]) {
    display: none;
  }
  *,
  *::before,
  *::after {
    box-sizing: border-box;
  }
  button,
  input,
  select {
    font: inherit;
    color: inherit;
    letter-spacing: inherit;
  }
  :focus-visible,
  :host([show='focus']) .control {
    outline: var(--stroke-focus) solid var(--color-focus);
    outline-offset: var(--stroke-focus-offset);
  }
  .hidden {
    position: absolute;
    inline-size: var(--stroke-1);
    block-size: var(--stroke-1);
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (prefers-reduced-motion: reduce) {
    *,
    *::before,
    *::after {
      transition: none !important;
      animation: none !important;
    }
  }
`;

/**
 * A component: it draws itself again when the language changes. The attribute `show` (`hover`,
 * `focus` or `pressed`) draws a state without a pointer, for the catalog alone.
 */
export class MgElement extends LitElement {
  #leave: (() => void) | undefined;

  override connectedCallback(): void {
    super.connectedCallback();
    this.#leave = onLanguage(() => {
      this.requestUpdate();
    });
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#leave?.();
  }

  /** Tells the page that the value of the component changed. */
  protected changed(detail: unknown): void {
    this.dispatchEvent(new CustomEvent('mg-change', { detail, bubbles: true, composed: true }));
  }
}

/** One of the choices of a component. */
export interface Choice {
  readonly value: string;
  readonly label: string;
  /** A second line, in a menu. */
  readonly note?: string;
  readonly disabled?: boolean;
}

/** The place of `index` after an arrow, Home or End in a row of `count`; another key has none. */
export function moved(key: string, index: number, count: number): number | undefined {
  switch (key) {
    case 'ArrowRight':
    case 'ArrowDown':
      return (index + 1) % count;
    case 'ArrowLeft':
    case 'ArrowUp':
      return (index - 1 + count) % count;
    case 'Home':
      return 0;
    case 'End':
      return count - 1;
    default:
      return undefined;
  }
}
