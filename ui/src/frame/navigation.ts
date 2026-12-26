import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, MgElement } from '../components/base';
import type { IconName } from '../components/icons';
import '../components/icon';
import './logo';

export interface Place {
  readonly value: string;
  readonly label: string;
  readonly icon: IconName;
  readonly href: string;
  /** How many things wait there for the person. */
  readonly count?: number;
}

/** The bar of the mini-host with its sections. On a narrow screen it is a row at the foot. */
@customElement('mg-navigation')
export class Navigation extends MgElement {
  static override styles = [
    base,
    css`
      nav {
        display: flex;
        flex-direction: column;
        gap: var(--space-4);
        inline-size: var(--frame-bar-expanded);
        block-size: 100%;
        padding: var(--space-16) var(--space-8);
        background: var(--mg-bar-surface);
        color: var(--mg-bar-text);
      }
      mg-logo {
        margin: 0 var(--space-8) var(--space-16);
        color: var(--mg-bar-strong);
      }
      a {
        position: relative;
        display: flex;
        align-items: center;
        gap: var(--space-12);
        min-block-size: max(var(--mg-row), var(--mg-control));
        padding-inline: var(--space-12);
        border-radius: var(--radius-control);
        color: inherit;
        font-weight: 500;
        text-decoration: none;
      }
      a:hover,
      :host([show='hover']) a:last-of-type {
        color: var(--mg-bar-strong);
      }
      a:active,
      :host([show='pressed']) a:last-of-type {
        transform: scale(0.98);
      }
      a:focus-visible,
      :host([show='focus']) a:last-of-type {
        outline: var(--stroke-focus) solid var(--mg-bar-text);
      }
      a[aria-current] {
        background: var(--mg-bar-selected-surface);
        color: var(--mg-bar-selected-text);
      }
      a[aria-current]::before {
        content: '';
        position: absolute;
        inset-block: var(--space-8);
        inset-inline-start: calc(var(--space-8) * -1);
        inline-size: var(--space-4);
        border-radius: var(--radius-full);
        background: var(--mg-bar-selected-mark);
      }
      b {
        margin-inline-start: auto;
        font: var(--font-size-label);
        font-variant-numeric: tabular-nums;
      }
      @media (width < 640px) {
        nav {
          flex-direction: row;
          justify-content: space-around;
          inline-size: 100%;
          block-size: auto;
          padding: var(--space-4);
        }
        mg-logo,
        b {
          display: none;
        }
        a {
          flex: 1 1 0;
          flex-direction: column;
          justify-content: center;
          gap: var(--space-2);
          min-inline-size: 0;
          padding: var(--space-4) var(--space-2);
          font: var(--font-size-label);
        }
        a[aria-current]::before {
          inset: calc(var(--space-4) * -1) var(--space-16) auto;
          inline-size: auto;
          block-size: var(--space-4);
        }
      }
    `,
  ];

  @property() label = '';
  @property() value = '';
  @property({ attribute: false }) places: readonly Place[] = [];

  override render() {
    return html`<nav aria-label=${this.label}>
      <mg-logo named bar></mg-logo>
      ${this.places.map(
        (place) =>
          html`<a href=${place.href} aria-current=${place.value === this.value ? 'page' : nothing}
            ><mg-icon size="20" name=${place.icon}></mg-icon><span>${place.label}</span>${
              place.count === undefined ? nothing : html`<b>${place.count}</b>`
            }</a
          >`,
      )}
    </nav>`;
  }
}
