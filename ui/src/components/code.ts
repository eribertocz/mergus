import { css, html } from 'lit';
import { customElement, property, state } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import './button';

/** The text of a file, a statement or a command, to read and to copy (MG-REQ-1455.7). */
@customElement('mg-code')
export class Code extends MgElement {
  static override styles = [
    base,
    css`
      figure {
        margin: 0;
        border-radius: var(--radius-control);
        background: var(--color-surface-sunken);
        box-shadow: 0 0 0 var(--stroke-1) var(--color-border);
      }
      figcaption {
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: var(--space-4) var(--space-4) 0 var(--space-12);
        font: var(--font-size-label);
        color: var(--color-text-dimmed);
      }
      pre {
        overflow-x: auto;
        margin: 0;
        padding: var(--space-4) var(--space-12) var(--space-12);
        font: var(--font-size-table-value);
        font-family: var(--mg-font-code);
        tab-size: 4;
      }
      code {
        font: inherit;
      }
    `,
  ];

  /** What it is: the path of the file, or what the statement does. */
  @property() label = '';
  @property() code = '';
  @state() private copied = false;

  readonly #copy = async (): Promise<void> => {
    await navigator.clipboard.writeText(this.code);
    this.copied = true;
  };

  protected override willUpdate(changes: Map<PropertyKey, unknown>): void {
    if (changes.has('code')) this.copied = false;
  }

  override render() {
    return html`<figure>
      <figcaption>
        <span>${this.label}</span>
        <mg-button kind="plain" icon=${this.copied ? 'check' : 'copy'} @click=${this.#copy}
          >${this.copied ? text('copied') : text('copy')}</mg-button
        >
      </figcaption>
      <pre tabindex="0" aria-label=${this.label}><code>${this.code}</code></pre>
    </figure>`;
  }
}
