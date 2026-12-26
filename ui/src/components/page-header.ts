import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from './base';

/** The head of a screen: its one title, one line that says what it tells, and its main action. */
@customElement('mg-page-header')
export class PageHeader extends MgElement {
  static override styles = [
    base,
    css`
      header {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-end;
        justify-content: space-between;
        gap: var(--space-16);
      }
      h1 {
        margin: 0;
        font: var(--font-size-title);
      }
      p {
        max-inline-size: var(--size-class-large-width);
        margin: var(--space-4) 0 0;
        color: var(--color-text-dimmed);
      }
    `,
  ];

  @property() heading = '';

  override render() {
    return html`<header>
      <div>
        <h1>${this.heading}</h1>
        <p><slot></slot></p>
      </div>
      <slot name="action"></slot>
    </header>`;
  }
}
