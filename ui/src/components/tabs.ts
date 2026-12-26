import { css, html, type PropertyValues } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, type Choice, MgElement, moved } from './base';

/**
 * A row of views of one thing, one chosen. With `compact` it is a small switch between ways to
 * see the same data. The arrows move and choose; the page shows the panel of the value.
 */
@customElement('mg-tabs')
export class Tabs extends MgElement {
  static override styles = [
    base,
    css`
      div {
        display: flex;
        gap: var(--space-4);
        overflow-x: auto;
        padding: var(--space-4);
        margin: calc(var(--space-4) * -1);
      }
      button {
        position: relative;
        flex: none;
        min-block-size: var(--mg-control);
        padding: var(--space-4) var(--space-12);
        border: 0;
        border-radius: var(--radius-control);
        background: transparent;
        color: var(--color-text-dimmed);
        font-weight: 500;
        cursor: pointer;
      }
      button:hover:enabled,
      :host([show='hover']) button:last-child {
        background: var(--color-skeleton);
        color: var(--color-text);
      }
      button:active:enabled,
      :host([show='pressed']) button:last-child {
        transform: scale(0.97);
      }
      :host([show='focus']) button[aria-selected='true'] {
        outline: var(--stroke-focus) solid var(--color-focus);
      }
      button::after {
        content: '';
        position: absolute;
        inset-inline: var(--space-12);
        inset-block-end: 0;
        block-size: var(--stroke-2);
        border-radius: var(--radius-full);
        background: var(--color-action);
        opacity: 0;
        transition: opacity var(--duration-touch) var(--easing-move);
      }
      button[aria-selected='true'] {
        color: var(--color-text);
      }
      button[aria-selected='true']::after {
        opacity: 1;
      }
      button:disabled {
        background: var(--color-surface-dimmed);
        box-shadow: inset 0 0 0 var(--stroke-1) var(--color-border);
        color: var(--color-text-dimmed);
        cursor: not-allowed;
      }
      :host([compact]) {
        display: inline-block;
      }
      :host([compact]) div {
        margin: 0;
        border-radius: var(--radius-control);
        background: var(--color-skeleton);
      }
      :host([compact]) button {
        min-block-size: var(--space-24);
        padding-block: var(--space-2);
        color: var(--color-text);
      }
      @media (pointer: coarse) {
        :host([compact]) button {
          min-block-size: var(--mg-control);
        }
      }
      :host([compact]) button:disabled {
        color: var(--color-text-dimmed);
      }
      :host([compact]) button::after {
        content: none;
      }
      :host([compact]) button[aria-selected='true'] {
        background: var(--color-surface);
        box-shadow: 0 0 0 var(--stroke-1) var(--color-border-control);
      }
    `,
  ];

  @property() label = '';
  @property() value = '';
  @property({ attribute: false }) choices: readonly Choice[] = [];
  @property({ type: Boolean, reflect: true }) compact = false;

  #choose(value: string): void {
    if (value === this.value) return;
    this.value = value;
    this.changed(value);
  }

  readonly #key = (event: KeyboardEvent): void => {
    const open = this.choices.filter((choice) => choice.disabled !== true);
    const index = open.findIndex((choice) => choice.value === this.value);
    const next = moved(event.key, index, open.length);
    const choice = next === undefined ? undefined : open[next];
    if (choice === undefined) return;
    event.preventDefault();
    this.#choose(choice.value);
    void this.updateComplete.then(() => {
      this.renderRoot.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
    });
  };

  protected override willUpdate(changes: PropertyValues<this>): void {
    if (changes.has('choices') && this.value === '') this.value = this.choices[0]?.value ?? '';
  }

  override render() {
    return html`<div role="tablist" aria-label=${this.label} @keydown=${this.#key}>
      ${this.choices.map((choice) => {
        const chosen = choice.value === this.value;
        return html`<button
          role="tab"
          type="button"
          aria-selected=${chosen ? 'true' : 'false'}
          tabindex=${chosen ? 0 : -1}
          ?disabled=${choice.disabled ?? false}
          @click=${() => {
            this.#choose(choice.value);
          }}
        >
          ${choice.label}
        </button>`;
      })}
    </div>`;
  }
}
