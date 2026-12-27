import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';

/**
 * The place of data that has not arrived, of the size the data has, so that nothing moves. It is
 * drawn after 200 ms: what comes before never blinks (MG-REQ-1442.4).
 */
@customElement('mg-skeleton')
export class Skeleton extends MgElement {
  static override styles = [
    base,
    css`
      span {
        display: flex;
        align-items: center;
        block-size: max(var(--mg-row), var(--mg-control));
      }
      span::before {
        content: '';
        inline-size: 100%;
        block-size: var(--space-12);
        border-radius: var(--radius-mark);
        background: var(--color-skeleton);
      }
      .early span::before {
        background: transparent;
      }
      span:nth-of-type(3n + 2)::before {
        inline-size: 80%;
      }
      span:nth-of-type(3n)::before {
        inline-size: 60%;
      }
    `,
  ];

  @property({ type: Number }) lines = 3;
  /** Before it is drawn. */
  @property({ type: Boolean, reflect: true }) early = true;
  #timer: ReturnType<typeof setTimeout> | undefined;

  override connectedCallback(): void {
    super.connectedCallback();
    const token = getComputedStyle(this).getPropertyValue('--delay-feedback');
    this.#timer = setTimeout(
      () => {
        this.early = false;
      },
      parseFloat(token) || 0,
    );
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    clearTimeout(this.#timer);
    this.early = true;
  }

  override render() {
    return html`<div role="status" class=${this.early ? 'early' : ''}>
      <b class="hidden">${text('loading')}</b>
      ${Array.from({ length: this.lines }, () => html`<span></span>`)}
    </div>`;
  }
}
