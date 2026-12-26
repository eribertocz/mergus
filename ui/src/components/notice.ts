import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from './base';
import type { IconName } from './icons';
import './icon';

const ICON: Readonly<Record<string, IconName>> = {
  error: 'circle-x',
  warning: 'triangle-alert',
  ok: 'circle-check',
  info: 'info',
};

/**
 * Something the person must know: a title, in the slot what to do about it and, in the slot
 * `action`, the button that does it.
 */
@customElement('mg-notice')
export class Notice extends MgElement {
  static override styles = [
    base,
    css`
      section {
        display: grid;
        grid-template-columns: auto minmax(0, 1fr);
        gap: var(--space-12);
        padding: var(--space-12) var(--space-16);
        border-radius: var(--radius-panel);
        background: var(--color-chip-drill-surface);
      }
      mg-icon {
        margin-block-start: var(--space-2);
      }
      .told {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: var(--space-12);
      }
      .told div {
        flex: 1 1 var(--size-class-small-width);
      }
      strong {
        font-weight: 600;
      }
      :host([kind='error']) section {
        background: var(--color-negative-surface);
      }
      :host([kind='error']) mg-icon {
        color: var(--color-negative);
      }
      :host([kind='warning']) section {
        background: var(--color-warning-surface);
      }
      :host([kind='warning']) mg-icon {
        color: var(--color-warning);
      }
      :host([kind='ok']) section {
        background: var(--color-positive-surface);
      }
      :host([kind='ok']) mg-icon {
        color: var(--color-positive);
      }
    `,
  ];

  @property({ reflect: true }) kind: 'info' | 'ok' | 'warning' | 'error' = 'info';
  @property() heading = '';

  override render() {
    return html`<section role=${this.kind === 'error' ? 'alert' : 'status'}>
      <mg-icon size="20" name=${ICON[this.kind] ?? 'info'}></mg-icon>
      <div class="told">
        <div><strong>${this.heading}</strong><br /><slot></slot></div>
        <slot name="action"></slot>
      </div>
    </section>`;
  }
}
