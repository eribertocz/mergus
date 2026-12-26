import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import type { IconName } from './icons';
import './icon';

/**
 * A button. `primary` is the one main action of a screen; `danger` confirms what cannot be
 * undone; `marked` is for what a person must not take for another. With `icon` and `only`, the
 * slot is its name and not drawn.
 */
@customElement('mg-button')
export class Button extends MgElement {
  static override shadowRootOptions = { ...MgElement.shadowRootOptions, delegatesFocus: true };
  static override styles = [
    base,
    css`
      :host {
        display: inline-block;
        vertical-align: middle;
      }
      button {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: var(--space-8);
        min-block-size: var(--mg-control);
        padding: var(--space-4) var(--space-12);
        border: var(--stroke-1) solid var(--color-border-control);
        border-radius: var(--radius-control);
        background: var(--color-surface);
        color: var(--color-text);
        font-weight: 500;
        text-align: start;
        cursor: pointer;
        transition: transform var(--duration-touch) var(--easing-move);
      }
      button:hover,
      :host([show='hover']) button {
        background: var(--color-surface-dimmed);
        border-color: var(--color-text-dimmed);
      }
      button:active,
      :host([show='pressed']) button {
        transform: scale(0.97);
      }
      :host([kind='primary']) button {
        border-color: transparent;
        background: var(--color-action);
        color: var(--color-text-on-action);
      }
      :host([kind='primary']) button:hover,
      :host([kind='primary'][show='hover']) button {
        background: var(
          --mg-action-hover,
          color-mix(in srgb, var(--color-action) 85%, var(--color-text))
        );
      }
      /* Red is only a failure (MG-REQ-1455.6): what cannot be undone is told by its weight. */
      :host([kind='danger']) button {
        border-color: transparent;
        background: var(--color-chip-selection-surface);
        color: var(--color-chip-selection-text);
      }
      :host([kind='danger']) button:hover,
      :host([kind='danger'][show='hover']) button {
        background: var(--color-text);
        color: var(--color-surface);
      }
      :host([kind='plain']) button {
        border-color: transparent;
        background: transparent;
      }
      :host([kind='plain']) button:hover,
      :host([kind='plain'][show='hover']) button {
        background: var(--color-skeleton);
      }
      /* What a person must not take for another: the environment that everyone uses. */
      :host([kind='marked']) button {
        border-color: currentColor;
        background: var(--color-warning-surface);
        color: var(--color-warning);
      }
      :host([only]) button {
        inline-size: var(--mg-control);
        padding: 0;
      }
      :host([disabled]) button:disabled {
        border-color: var(--color-border);
        background: var(--color-surface-dimmed);
        color: var(--color-text-dimmed);
        cursor: not-allowed;
        transform: none;
      }
      :host([busy]) button {
        cursor: progress;
      }
    `,
  ];

  @property({ reflect: true }) kind: 'primary' | 'quiet' | 'danger' | 'plain' | 'marked' = 'quiet';
  @property() icon: IconName | undefined;
  @property({ type: Boolean, reflect: true }) only = false;
  @property({ type: Boolean, reflect: true }) disabled = false;
  /** What it started has not ended: it says so, and does not start again. */
  @property({ type: Boolean, reflect: true }) busy = false;

  readonly #click = (event: Event): void => {
    if (this.busy) event.stopImmediatePropagation();
  };

  override render() {
    const icon = this.busy ? 'loader-circle' : this.icon;
    return html`<button
      class="control"
      type="button"
      ?disabled=${this.disabled}
      aria-busy=${this.busy ? 'true' : nothing}
      @click=${this.#click}
    >
      ${icon === undefined ? nothing : html`<mg-icon name=${icon} ?turning=${this.busy}></mg-icon>`}
      <span class=${this.only ? 'hidden' : ''}><slot></slot></span>
      ${this.busy ? html`<span class="hidden">${text('busy')}</span>` : nothing}
    </button>`;
  }
}
