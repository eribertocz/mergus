import { css, html, type PropertyValues } from 'lit';
import { customElement, property, query } from 'lit/decorators.js';
import { base, MgElement } from './base';
import { overlay } from './overlay';
import './icon';

/**
 * What an action did, for a moment, at the foot of the page, with the way back in the slot
 * `action`. It never takes the focus, and stays while the pointer or the focus is on it.
 */
@customElement('mg-toast')
export class Toast extends MgElement {
  static override styles = [
    base,
    overlay,
    css`
      .over {
        position: fixed;
        inset: auto auto var(--space-24) 50%;
        max-inline-size: calc(100vw - var(--space-32));
        margin: 0;
        padding: var(--space-8) var(--space-8) var(--space-8) var(--space-16);
        translate: -50% 0;
        background: var(--color-chip-selection-surface);
        color: var(--color-chip-selection-text);
      }
      .row {
        display: flex;
        align-items: center;
        gap: var(--space-12);
        min-block-size: var(--mg-control);
      }
      /* The width of the page, over the bar at its foot. */
      @media (width < 640px) {
        .over {
          inset: auto var(--space-16) calc(var(--frame-bar-collapsed) + var(--space-16));
          inline-size: auto;
          max-inline-size: none;
          translate: none;
        }
        [role='status'] {
          flex: 1;
        }
      }
    `,
  ];

  @property({ type: Boolean, reflect: true }) open = false;
  @query('.over') private readonly box!: HTMLElement;
  #timer: ReturnType<typeof setTimeout> | undefined;

  readonly #wait = (): void => {
    clearTimeout(this.#timer);
    const token = getComputedStyle(this).getPropertyValue('--delay-long-wait');
    this.#timer = setTimeout(() => {
      this.open = false;
      this.changed(false);
    }, parseFloat(token));
  };

  readonly #stay = (): void => {
    clearTimeout(this.#timer);
  };

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    clearTimeout(this.#timer);
  }

  protected override updated(changes: PropertyValues<this>): void {
    if (!changes.has('open')) return;
    this.box.togglePopover(this.open);
    if (this.open) this.#wait();
    else this.#stay();
  }

  override render() {
    return html`<div
      class="over"
      popover="manual"
      @pointerenter=${this.#stay}
      @pointerleave=${this.#wait}
      @focusin=${this.#stay}
      @focusout=${this.#wait}
    >
      <div class="row">
        <span role="status"><slot></slot></span>
        <slot name="action"></slot>
      </div>
    </div>`;
  }
}
