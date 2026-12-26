import { css, html, nothing } from 'lit';
import { customElement, property, query } from 'lit/decorators.js';
import { base, type Choice, MgElement, moved } from './base';
import type { Button } from './button';
import type { IconName } from './icons';
import { overlay } from './overlay';
import './button';
import './icon';

/**
 * The actions on one thing that are not its main one. With `named`, its button shows `label`, and
 * with a `value` it is a choice of one, whose list marks the one in use.
 */
@customElement('mg-menu')
export class Menu extends MgElement {
  static override styles = [
    base,
    overlay,
    css`
      :host {
        display: inline-block;
      }
      .over {
        position: fixed;
        inset: auto;
        margin: 0;
        min-inline-size: var(--size-class-small-height);
        padding: var(--space-4);
      }
      .over button {
        display: grid;
        grid-template-columns: minmax(0, 1fr) auto;
        align-items: center;
        column-gap: var(--space-12);
        inline-size: 100%;
        min-block-size: var(--mg-control);
        padding: var(--space-4) var(--space-12);
        border: 0;
        border-radius: var(--radius-control);
        background: transparent;
        text-align: start;
        cursor: pointer;
      }
      .over small {
        grid-column: 1;
        font: var(--font-size-label);
        color: var(--color-text-dimmed);
      }
      .over mg-icon {
        grid-area: 1 / 2 / span 2;
      }
      .over button:is(:hover, :focus-visible) {
        background: var(--color-selection);
      }
      .over button:active {
        transform: scale(0.98);
      }
      .over button:disabled {
        background: transparent;
        color: var(--color-text-dimmed);
        cursor: not-allowed;
      }
    `,
  ];

  @property() label = '';
  @property() icon: IconName = 'ellipsis';
  @property() kind: Button['kind'] = 'plain';
  @property({ type: Boolean }) named = false;
  @property() value: string | undefined;
  @property({ attribute: false }) choices: readonly Choice[] = [];
  @query('.over') private readonly list!: HTMLElement;
  @query('mg-button') private readonly opener!: Button;

  /** Opens the list under its button, or over it when it would leave the window. */
  readonly #toggle = (): void => {
    if (this.list.matches(':popover-open')) {
      this.list.hidePopover();
      return;
    }
    this.list.showPopover();
    const from = this.opener.getBoundingClientRect();
    const under = from.bottom + this.list.offsetHeight <= window.innerHeight;
    const left = Math.min(from.left, window.innerWidth - this.list.offsetWidth);
    this.list.style.left = `${Math.max(0, left)}px`;
    this.list.style.top = `${under ? from.bottom : from.top - this.list.offsetHeight}px`;
    const items = this.#items();
    (items.find((item) => item.getAttribute('aria-checked') === 'true') ?? items[0])?.focus();
  };

  #items(): HTMLButtonElement[] {
    return [...this.list.querySelectorAll<HTMLButtonElement>('button:enabled')];
  }

  readonly #key = (event: KeyboardEvent): void => {
    const items = this.#items();
    const index = items.findIndex((item) => item.matches(':focus'));
    const next = moved(event.key, index, items.length);
    if (next === undefined) return;
    event.preventDefault();
    items[next]?.focus();
  };

  override render() {
    const picks = this.value !== undefined;
    return html`<mg-button
        kind=${this.kind}
        icon=${this.icon}
        ?only=${!this.named}
        @click=${this.#toggle}
        >${this.label}</mg-button
      >
      <div class="over" popover role="menu" aria-label=${this.label} @keydown=${this.#key}>
        ${this.choices.map(
          (choice) =>
            html`<button
              role=${picks ? 'menuitemradio' : 'menuitem'}
              aria-checked=${picks ? String(choice.value === this.value) : nothing}
              type="button"
              tabindex="-1"
              ?disabled=${choice.disabled ?? false}
              @click=${() => {
                this.list.hidePopover();
                this.opener.focus();
                this.changed(choice.value);
              }}
            >
              ${choice.label}${
                choice.note === undefined ? nothing : html`<small>${choice.note}</small>`
              }${
                picks && choice.value === this.value
                  ? html`<mg-icon name="check"></mg-icon>`
                  : nothing
              }
            </button>`,
        )}
      </div>`;
  }
}
