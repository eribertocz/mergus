import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';

/** The place of data that has not arrived, of the size the data has, so that nothing moves. */
@customElement('mg-skeleton')
export class Skeleton extends MgElement {
  static override styles = [
    base,
    css`
      span {
        display: flex;
        align-items: center;
        block-size: var(--mg-row);
      }
      span::before {
        content: '';
        inline-size: 100%;
        block-size: var(--space-12);
        border-radius: var(--radius-mark);
        background: var(--color-skeleton);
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

  override render() {
    return html`<div role="status">
      <b class="hidden">${text('loading')}</b>
      ${Array.from({ length: this.lines }, () => html`<span></span>`)}
    </div>`;
  }
}
