import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { unsafeSVG } from 'lit/directives/unsafe-svg.js';
import horizontal from '../../../spec/ui/logo/mergus-horizontal.svg?raw';
import mark from '../../../spec/ui/logo/mergus-mark.svg?raw';
import small from '../../../spec/ui/logo/mergus-mark-small.svg?raw';
import { base, MgElement } from '../components/base';

/**
 * The logo of Mergus, from the files the owner approved (MG-REQ-1427): three columns, the layers
 * raw, intermediate and gold. The files for a light ground, a dark one and one ink differ only
 * in their colors, which here are tokens of the frame. It follows its ground: with `bar`, that
 * of the bar.
 */
@customElement('mg-logo')
export class Logo extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: inline-block;
        block-size: var(--logo-height);
      }
      :host([large]) {
        block-size: var(--signin-logo-height);
      }
      svg {
        display: block;
        max-inline-size: 100%;
        block-size: 100%;
      }
      svg > :is(g, path) {
        fill: var(--mg-logo-dots);
      }
      svg > rect {
        fill: var(--mg-logo-bar);
      }
      :host([bar]) svg > :is(g, path) {
        fill: var(--mg-bar-logo-dots);
      }
      :host([bar]) svg > rect {
        fill: var(--mg-bar-logo-bar);
      }
    `,
  ];

  /** With its word. */
  @property({ type: Boolean, reflect: true }) named = false;
  /** Over 32 pixels. */
  @property({ type: Boolean, reflect: true }) large = false;
  /** On the bar, which is a dark ground in every theme. */
  @property({ type: Boolean, reflect: true }) bar = false;

  override render() {
    // The text is a file of the build, never data. Each file says its own name.
    if (this.named) return html`${unsafeSVG(horizontal)}`;
    return html`${unsafeSVG(this.large ? mark : small)}`;
  }
}
