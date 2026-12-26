import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from './base';
import './notice';
import './skeleton';

/**
 * A part of a screen, with its title and its actions. While `busy` its content is a skeleton;
 * with an `error`, what failed and, in the slot `fix`, what to do.
 */
@customElement('mg-panel')
export class Panel extends MgElement {
  static override styles = [
    base,
    css`
      section {
        overflow: hidden;
        border-radius: var(--radius-panel);
        background: var(--color-surface);
        box-shadow: var(--mg-shadow);
      }
      header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--space-8);
        min-block-size: var(--panel-header-comfortable);
        padding: var(--space-8) var(--space-16) 0;
      }
      h2 {
        margin: 0;
        font: var(--font-size-panel-title);
      }
      .body {
        padding: var(--space-8) var(--space-16) var(--space-16);
      }
    `,
  ];

  @property() heading = '';
  @property() error = '';
  @property({ type: Boolean, reflect: true }) busy = false;
  @property({ type: Number }) lines = 3;

  #body() {
    if (this.busy) return html`<mg-skeleton lines=${this.lines}></mg-skeleton>`;
    if (this.error === '') return html`<slot></slot>`;
    return html`<mg-notice kind="error" heading=${this.error}>
      <slot name="fix"></slot>
      <slot name="retry" slot="action"></slot>
    </mg-notice>`;
  }

  override render() {
    return html`<section aria-labelledby="heading" aria-busy=${this.busy ? 'true' : nothing}>
      <header>
        <h2 id="heading">${this.heading}</h2>
        <slot name="actions"></slot>
      </header>
      <div class="body">${this.#body()}</div>
    </section>`;
  }
}
