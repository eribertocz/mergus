import { css, html, type PropertyValues } from 'lit';
import { customElement, property, query } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import { overlay } from './overlay';
import './button';

/**
 * A question over the page, which waits until it is answered. With `side`, a panel at the edge
 * that shows more about one thing. Escape and the cross close it, and the focus goes back. The
 * focus starts in the action that has `first`.
 */
@customElement('mg-dialog')
export class Dialog extends MgElement {
  static override styles = [
    base,
    overlay,
    css`
      dialog {
        inline-size: min(var(--dialog-width), calc(100vw - var(--space-32)));
        max-block-size: calc(100dvh - var(--space-48));
        padding: var(--space-24);
      }
      dialog::backdrop {
        background: var(--color-scrim);
        opacity: 0;
        transition:
          opacity var(--duration-open) var(--easing-enter),
          display var(--duration-open) allow-discrete,
          overlay var(--duration-open) allow-discrete;
      }
      dialog[open]::backdrop {
        opacity: 1;
      }
      @starting-style {
        dialog[open]::backdrop {
          opacity: 0;
        }
      }
      @media (prefers-reduced-motion: reduce) {
        dialog::backdrop {
          transition: none;
        }
      }
      :host([side]) dialog {
        inset-block: 0;
        inset-inline: auto 0;
        inline-size: min(var(--size-class-medium-width), 100vw);
        max-inline-size: none;
        block-size: 100dvh;
        max-block-size: none;
        margin: 0;
        border-radius: 0;
        transform: translateX(var(--space-8));
      }
      :host([side]) dialog[open] {
        transform: none;
      }
      @starting-style {
        :host([side]) dialog[open] {
          transform: translateX(var(--space-8));
        }
      }
      header {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: var(--space-16);
        margin-block-end: var(--space-12);
      }
      /* Its first line is in the middle of the cross. */
      h2 {
        margin: calc((var(--mg-control) - 1lh) / 2) 0 0;
        font: var(--font-size-panel-title);
      }
      footer {
        display: flex;
        flex-wrap: wrap;
        justify-content: flex-end;
        gap: var(--space-12);
        margin-block-start: var(--space-24);
      }
      .none {
        margin: 0;
      }
    `,
  ];

  @property() heading = '';
  @property({ type: Boolean, reflect: true }) open = false;
  @property({ type: Boolean, reflect: true }) side = false;
  @query('dialog') private readonly dialog!: HTMLDialogElement;

  protected override updated(changes: PropertyValues<this>): void {
    if (!changes.has('open') || this.open === this.dialog.open) return;
    if (!this.open) {
      this.dialog.close();
      return;
    }
    this.dialog.showModal();
    const first = this.querySelector<MgElement>('[first]');
    // One that was just added has nothing to focus yet.
    void first?.updateComplete.then(() => {
      if (this.open) first.focus();
    });
  }

  readonly #acts = (): void => {
    this.requestUpdate();
  };

  readonly #closed = (): void => {
    this.open = false;
    this.changed(false);
  };

  readonly #close = (): void => {
    this.dialog.close();
  };

  override render() {
    return html`<dialog class="over" aria-labelledby="heading" @close=${this.#closed}>
      <header>
        <h2 id="heading">${this.heading}</h2>
        <mg-button kind="plain" icon="x" only @click=${this.#close}>${text('close')}</mg-button>
      </header>
      <slot></slot>
      <footer class=${this.querySelector('[slot="actions"]') === null ? 'none' : ''}>
        <slot name="actions" @slotchange=${this.#acts}></slot>
      </footer>
    </dialog>`;
  }
}
