import { css, html, nothing } from 'lit';
import { customElement, property, query, state } from 'lit/decorators.js';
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
      p {
        margin: var(--space-4) var(--space-12);
        font: var(--font-size-label);
      }
      code {
        font: inherit;
      }
    `,
  ];

  /** What it is: the path of the file, or what the statement does. */
  @property() label = '';
  @property() code = '';
  @state() private copied: 'no' | 'yes' | 'by-hand' = 'no';
  @query('code') private readonly body!: HTMLElement;

  /**
   * Selects the text and copies it. A piece is in a frame where the browser gives no clipboard to
   * write, only this command. When the browser refuses it, the text stays selected (MG-REQ-1457.3).
   */
  readonly #copy = (): void => {
    getSelection()?.selectAllChildren(this.body);
    const whole = (event: ClipboardEvent): void => {
      event.clipboardData?.setData('text/plain', this.code);
      event.preventDefault();
    };
    document.addEventListener('copy', whole, { once: true, capture: true });
    // eslint-disable-next-line @typescript-eslint/no-deprecated -- the one way in a sandbox.
    this.copied = document.execCommand('copy') ? 'yes' : 'by-hand';
    document.removeEventListener('copy', whole, { capture: true });
  };

  protected override willUpdate(changes: Map<PropertyKey, unknown>): void {
    if (changes.has('code')) this.copied = 'no';
  }

  override render() {
    return html`<figure>
      <figcaption>
        <span>${this.label}</span>
        <mg-button
          kind="plain"
          icon=${this.copied === 'yes' ? 'check' : 'copy'}
          @click=${this.#copy}
          >${this.copied === 'yes' ? text('copied') : text('copy')}</mg-button
        >
      </figcaption>
      ${this.copied === 'by-hand' ? html`<p role="status">${text('copy-by-hand')}</p>` : nothing}
      <pre tabindex="0" aria-label=${this.label}><code>${this.code}</code></pre>
    </figure>`;
  }
}
