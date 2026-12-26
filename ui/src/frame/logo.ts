import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from '../components/base';

/**
 * The logo of Mergus: the head of the bird, whose crest is three streams that merge into one.
 * It takes its colors from the brand of the tokens, the only place where Coral is
 * (MG-REQ-1480.1). It is shown only by the frame of the mini-host.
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
      svg {
        display: block;
        block-size: 100%;
      }
      .stream {
        fill: none;
        stroke-linecap: round;
        stroke-width: 3;
      }
      .one,
      .three {
        stroke: var(--mg-brand-salmon);
      }
      .two {
        stroke: var(--mg-brand-coral);
      }
      .head {
        fill: var(--mg-brand-petroleum);
        stroke: var(--mg-brand-salmon);
      }
      .beak {
        fill: var(--mg-brand-coral);
      }
      .eye {
        fill: var(--mg-brand-bone);
      }
    `,
  ];

  /** Draws the name next to the bird. */
  @property({ type: Boolean, reflect: true }) named = false;

  override render() {
    return html`<svg
        viewBox="0 0 48 32"
        role="img"
        aria-label=${this.named ? nothing : 'Mergus'}
        aria-hidden=${this.named ? 'true' : nothing}
      >
        <path class="stream one" d="M3 6C11 6 14 11 22 14" />
        <path class="stream two" d="M2 15C9 15 14 15 21 16" />
        <path class="stream three" d="M4 25C11 24 14 20 22 18" />
        <path class="beak" d="M34 13L47 17.5C47 19.5 45 20 43 20L33 20Z" />
        <circle class="head" cx="28" cy="16" r="9" />
        <circle class="eye" cx="31" cy="14" r="1.75" />
      </svg>
      ${this.named ? html`<span>Mergus</span>` : nothing}`;
  }
}
