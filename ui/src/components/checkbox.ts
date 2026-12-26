import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from './base';
import { note } from './field';
import './icon';

/**
 * A yes or no. With `now`, a switch: what it says happens at once; without it, a box whose value
 * waits for the button of its form.
 */
@customElement('mg-checkbox')
export class Checkbox extends MgElement {
  static override shadowRootOptions = { ...MgElement.shadowRootOptions, delegatesFocus: true };
  static override styles = [
    base,
    css`
      label {
        display: inline-flex;
        align-items: center;
        gap: var(--space-8);
        min-block-size: var(--space-24);
        cursor: pointer;
      }
      @media (pointer: coarse) {
        label {
          min-block-size: var(--mg-control);
        }
      }
      .mark {
        position: relative;
        display: inline-grid;
        flex: none;
        place-items: center;
        inline-size: var(--icon-20);
        block-size: var(--icon-20);
        border: var(--stroke-1-5) solid var(--color-border-control);
        border-radius: var(--radius-mark);
        background: var(--color-surface);
        color: var(--color-text-on-action);
      }
      input {
        position: absolute;
        inset: 0;
        margin: 0;
        inline-size: 100%;
        block-size: 100%;
        opacity: 0;
        cursor: inherit;
      }
      .mark:has(:focus-visible),
      :host([show='focus']) .mark {
        outline: var(--stroke-focus) solid var(--color-focus);
        outline-offset: var(--stroke-focus-offset);
      }
      label:hover .mark,
      :host([show='hover']) .mark {
        border-color: var(--color-text);
      }
      label:active .mark,
      :host([show='pressed']) .mark {
        transform: scale(0.94);
      }
      .mark mg-icon {
        opacity: 0;
        transition: opacity var(--duration-touch) var(--easing-move);
      }
      :host([checked]) .mark {
        border-color: var(--color-action);
        background: var(--color-action);
      }
      :host([checked]) mg-icon {
        opacity: 1;
      }
      :host([now]) .mark {
        inline-size: calc(var(--icon-20) * 2);
        border-radius: var(--radius-full);
      }
      .knob {
        justify-self: start;
        inline-size: var(--space-12);
        block-size: var(--space-12);
        margin-inline: var(--space-2);
        border-radius: var(--radius-full);
        background: var(--color-border-control);
        transition: transform var(--duration-touch) var(--easing-move);
      }
      :host([checked]) .knob {
        background: var(--color-text-on-action);
        transform: translateX(var(--icon-20));
      }
      :host([disabled]) label {
        color: var(--color-text-dimmed);
        cursor: not-allowed;
      }
      :host([disabled]) .mark {
        border-color: var(--color-border);
        background: var(--color-surface-dimmed);
        color: var(--color-text-dimmed);
        transform: none;
      }
      :host([disabled][checked]) .knob {
        background: var(--color-text-dimmed);
      }
      .wrong .mark {
        border-color: var(--color-negative);
      }
      p {
        display: flex;
        align-items: flex-start;
        gap: var(--space-4);
        margin: var(--space-4) 0 0;
        font: var(--font-size-label);
        color: var(--color-text-dimmed);
      }
      .error {
        color: var(--color-negative);
      }
    `,
  ];

  @property() label = '';
  @property() hint = '';
  @property() error = '';
  @property({ type: Boolean, reflect: true }) checked = false;
  @property({ type: Boolean, reflect: true }) now = false;
  @property({ type: Boolean, reflect: true }) disabled = false;

  readonly #change = (event: Event): void => {
    this.checked = (event.target as HTMLInputElement).checked;
    this.changed(this.checked);
  };

  override render() {
    const told = this.hint !== '' || this.error !== '';
    return html`<label class=${this.error === '' ? '' : 'wrong'}>
        <span class="mark">
          <input
            type="checkbox"
            role=${this.now ? 'switch' : nothing}
            .checked=${this.checked}
            ?disabled=${this.disabled}
            aria-invalid=${this.error === '' ? nothing : 'true'}
            aria-describedby=${told ? 'note' : nothing}
            @change=${this.#change}
          />
          ${this.now ? html`<span class="knob"></span>` : html`<mg-icon name="check"></mg-icon>`}
        </span>
        <span>${this.label}</span>
      </label>
      ${note(this.hint, this.error)}`;
  }
}
