import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from './base';
import './icon';

/** The style of a control a person writes or picks in, with its label, hint and error. */
export const fieldStyle = css`
  label {
    display: block;
    margin-block-end: var(--space-4);
    font: var(--font-size-label);
    color: var(--color-text);
  }
  .control {
    inline-size: 100%;
    min-block-size: var(--mg-control);
    padding: var(--space-4) var(--space-12);
    border: var(--stroke-1) solid var(--color-border-control);
    border-radius: var(--radius-control);
    background: var(--color-surface);
    color: var(--color-text);
  }
  .control::placeholder {
    color: var(--color-text-dimmed);
    opacity: 1;
  }
  .control:hover,
  :host([show='hover']) .control {
    border-color: var(--color-text);
  }
  .control:disabled {
    border-color: var(--color-border);
    background: var(--color-surface-dimmed);
    color: var(--color-text-dimmed);
    cursor: not-allowed;
  }
  .control[aria-invalid='true'] {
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
`;

/** The hint of a control or, when there is one, its error: what is wrong and what to do. */
export function note(hint: string, error: string) {
  if (error !== '') {
    return html`<p id="note" class="error">
      <mg-icon name="circle-x"></mg-icon><span>${error}</span>
    </p>`;
  }
  return hint === '' ? nothing : html`<p id="note">${hint}</p>`;
}

/** A line of text a person writes. */
@customElement('mg-field')
export class Field extends MgElement {
  static override shadowRootOptions = { ...MgElement.shadowRootOptions, delegatesFocus: true };
  static override styles = [base, fieldStyle];

  @property() label = '';
  @property() hint = '';
  @property() error = '';
  @property() value = '';
  @property() placeholder = '';
  @property() type: 'text' | 'search' | 'number' | 'password' = 'text';
  @property({ type: Boolean, reflect: true }) disabled = false;

  readonly #input = (event: Event): void => {
    this.value = (event.target as HTMLInputElement).value;
    this.changed(this.value);
  };

  override render() {
    const told = this.hint !== '' || this.error !== '';
    return html`<label for="control">${this.label}</label>
      <input
        id="control"
        class="control"
        type=${this.type}
        placeholder=${this.placeholder}
        .value=${this.value}
        ?disabled=${this.disabled}
        aria-invalid=${this.error === '' ? nothing : 'true'}
        aria-describedby=${told ? 'note' : nothing}
        @input=${this.#input}
      />
      ${note(this.hint, this.error)}`;
  }
}
