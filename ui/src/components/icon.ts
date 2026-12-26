import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { unsafeSVG } from 'lit/directives/unsafe-svg.js';
import { base, MgElement } from './base';
import { ICONS, type IconName } from './icons';

/** An icon of Lucide. Without a `label` it only decorates, and a screen reader skips it. */
@customElement('mg-icon')
export class Icon extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: inline-flex;
        flex: none;
        inline-size: var(--icon-16);
        block-size: var(--icon-16);
        color: inherit;
      }
      :host([size='20']) {
        inline-size: var(--icon-20);
        block-size: var(--icon-20);
      }
      :host([size='24']) {
        inline-size: var(--icon-24);
        block-size: var(--icon-24);
      }
      /* The one motion that loops: the sign of what is running (MG-REQ-1481.2). */
      :host([turning]) span {
        animation: turn calc(var(--duration-open) * 5) var(--easing-move) infinite;
      }
      @keyframes turn {
        to {
          transform: rotate(1turn);
        }
      }
      span,
      svg {
        display: block;
        inline-size: 100%;
        block-size: 100%;
      }
    `,
  ];

  @property() name: IconName = 'circle-help';
  @property({ reflect: true }) size: '16' | '20' | '24' = '16';
  @property() label = '';
  @property({ type: Boolean, reflect: true }) turning = false;

  override render() {
    // The text is a file of the build, never data.
    return html`<span
      role=${this.label === '' ? nothing : 'img'}
      aria-label=${this.label === '' ? nothing : this.label}
      aria-hidden=${this.label === '' ? 'true' : nothing}
      >${unsafeSVG(ICONS[this.name])}</span
    >`;
  }
}
