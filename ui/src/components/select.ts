import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, type Choice, MgElement } from './base';
import { fieldStyle, note } from './field';

/** One choice of a list, with the list of the browser. */
@customElement('mg-select')
export class Select extends MgElement {
  static override shadowRootOptions = { ...MgElement.shadowRootOptions, delegatesFocus: true };
  static override styles = [
    base,
    fieldStyle,
    css`
      .box {
        position: relative;
      }
      .control {
        appearance: none;
        padding-inline-end: var(--space-32);
      }
      mg-icon {
        position: absolute;
        inset-inline-end: var(--space-8);
        inset-block-start: calc((var(--mg-control) - var(--icon-16)) / 2);
        pointer-events: none;
      }
      p mg-icon {
        position: static;
      }
    `,
  ];

  @property() label = '';
  @property() hint = '';
  @property() error = '';
  @property() value = '';
  @property({ attribute: false }) choices: readonly Choice[] = [];
  @property({ type: Boolean, reflect: true }) disabled = false;

  readonly #change = (event: Event): void => {
    this.value = (event.target as HTMLSelectElement).value;
    this.changed(this.value);
  };

  override render() {
    const told = this.hint !== '' || this.error !== '';
    return html`<label for="control">${this.label}</label>
      <div class="box">
        <select
          id="control"
          class="control"
          ?disabled=${this.disabled}
          aria-invalid=${this.error === '' ? nothing : 'true'}
          aria-describedby=${told ? 'note' : nothing}
          @change=${this.#change}
        >
          ${this.choices.map(
            (choice) =>
              html`<option
                value=${choice.value}
                .selected=${choice.value === this.value}
                ?disabled=${choice.disabled ?? false}
              >
                ${choice.label}
              </option>`,
          )}
        </select>
        <mg-icon name="chevron-down"></mg-icon>
      </div>
      ${note(this.hint, this.error)}`;
  }
}
