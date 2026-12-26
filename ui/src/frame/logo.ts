import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { unsafeSVG } from 'lit/directives/unsafe-svg.js';
import mark from '../../../spec/ui/logo/mergus-mark.svg?raw';
import small from '../../../spec/ui/logo/mergus-mark-small.svg?raw';
import { base, MgElement } from '../components/base';

/**
 * The logo of Mergus, from the drawings the owner approved (MG-REQ-1427): three streams that
 * become one head, and a beak. Its colors are tokens of the frame, the only place where Coral is
 * (MG-REQ-1480.1). It goes on the ground, on a panel or, with `bar`, on the bar.
 */
@customElement('mg-logo')
export class Logo extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: inline-flex;
        align-items: center;
        gap: var(--space-8);
        color: inherit;
        font: var(--font-size-panel-title);
        block-size: var(--logo-height);
      }
      :host([large]) {
        gap: var(--space-16);
        font: var(--font-size-figure);
        block-size: var(--signin-logo-height);
      }
      .mark,
      svg {
        display: block;
        block-size: 100%;
      }
      path:first-child {
        fill: var(--mg-logo-body);
      }
      path:last-child {
        fill: var(--mg-logo-beak);
      }
      :host([bar]) path:first-child {
        fill: var(--mg-bar-logo-body);
      }
      :host([bar]) path:last-child {
        fill: var(--mg-bar-logo-beak);
      }
    `,
  ];

  /** Writes the word at the right of the drawing. */
  @property({ type: Boolean, reflect: true }) named = false;
  /** Over 32 pixels, with the drawing that has an eye. */
  @property({ type: Boolean, reflect: true }) large = false;
  /** On the bar, which is a dark ground in every theme. */
  @property({ type: Boolean, reflect: true }) bar = false;

  override render() {
    // The text is a file of the build, never data.
    return html`<span
        class="mark"
        role=${this.named ? nothing : 'img'}
        aria-label=${this.named ? nothing : 'Mergus'}
        aria-hidden=${this.named ? 'true' : nothing}
        >${unsafeSVG(this.large ? mark : small)}</span
      >
      ${this.named ? html`<span>mergus</span>` : nothing}`;
  }
}
