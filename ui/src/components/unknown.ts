import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';

/** A value that is not known, with the reason: never 0 and never blank (MG-REQ-1442.4). */
@customElement('mg-unknown')
export class Unknown extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: inline;
        color: var(--color-text-dimmed);
      }
    `,
  ];

  @property() reason = '';

  override render() {
    return html`${text('unknown', { reason: this.reason })}`;
  }
}
