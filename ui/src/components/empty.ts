import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from './base';
import type { IconName } from './icons';
import './icon';

/** What a list shows when it has nothing: why, and the way to have something. */
@customElement('mg-empty')
export class Empty extends MgElement {
  static override styles = [
    base,
    css`
      section {
        display: grid;
        justify-items: center;
        gap: var(--space-8);
        padding: var(--space-32) var(--space-16);
        text-align: center;
      }
      mg-icon {
        color: var(--color-text-dimmed);
      }
      strong {
        font: var(--font-size-panel-title);
      }
      div {
        max-inline-size: var(--size-class-medium-width);
        color: var(--color-text-dimmed);
      }
    `,
  ];

  @property() icon: IconName = 'inbox';
  @property() heading = '';

  override render() {
    return html`<section>
      <mg-icon size="24" name=${this.icon}></mg-icon>
      <strong>${this.heading}</strong>
      <div><slot></slot></div>
      <slot name="action"></slot>
    </section>`;
  }
}
