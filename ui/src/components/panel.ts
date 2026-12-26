import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { clock } from '../text/formats';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import './empty';
import './notice';
import './skeleton';
import './status';

/**
 * A part of a screen, with its title and its actions, in one of five states (MG-REQ-1442.4).
 * While `busy` its content is a skeleton; with an `error`, what failed, in the slot `fix` what to
 * do, and `where`; with `empty`, that it has nothing, in the slot `why` what it is for and in
 * `first` the first step; with `since`, its content and since when that may be old.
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
      /* What comes at once is drawn once, with its own height. */
      section:has(mg-skeleton[early]) {
        visibility: hidden;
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
      small {
        display: block;
        margin-block-start: var(--space-4);
        font: var(--font-size-label);
        color: var(--color-text-dimmed);
      }
      .body {
        padding: var(--space-8) var(--space-16) var(--space-16);
      }
    `,
  ];

  @property() heading = '';
  @property() error = '';
  @property() where = '';
  @property() empty = '';
  @property({ attribute: false }) since: Date | undefined;
  @property({ type: Boolean, reflect: true }) busy = false;
  @property({ type: Number }) lines = 3;

  #body() {
    if (this.busy) return html`<mg-skeleton lines=${this.lines}></mg-skeleton>`;
    if (this.empty !== '') {
      return html`<mg-empty heading=${this.empty}>
        <slot name="why"></slot>
        <slot name="first" slot="action"></slot>
      </mg-empty>`;
    }
    if (this.error === '') return html`<slot></slot>`;
    return html`<mg-notice kind="error" heading=${this.error}>
      <slot name="fix"></slot>
      ${this.where === '' ? nothing : html`<small>${this.where}</small>`}
      <slot name="retry" slot="action"></slot>
    </mg-notice>`;
  }

  override render() {
    return html`<section aria-labelledby="heading" aria-busy=${this.busy ? 'true' : nothing}>
      <header>
        <h2 id="heading">${this.heading}</h2>
        ${
          this.since === undefined
            ? nothing
            : html`<mg-status state="warning"
                >${text('part-stale', { time: clock(this.since) })}</mg-status
              >`
        }
        <slot name="actions"></slot>
      </header>
      <div class="body">${this.#body()}</div>
    </section>`;
  }
}
