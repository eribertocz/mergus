import { css, html, nothing, type TemplateResult } from 'lit';
import { customElement, property, query } from 'lit/decorators.js';
import { base, MgElement } from '../components/base';
import type { IconName } from '../components/icons';
import { overlay } from '../components/overlay';
import { Narrow } from '../components/narrow';
import '../components/icon';
import './logo';

export interface Place {
  readonly value: string;
  readonly label: string;
  readonly icon: IconName;
  readonly href: string;
  /** How many things wait there for the person. */
  readonly count?: number;
  /** The same in words, for who does not see the number. */
  readonly counted?: string;
  /** On a narrow screen it is under "More" (MG-REQ-1421.3). */
  readonly rest?: boolean;
}

/**
 * The bar of the mini-host with its sections, what the slot `head` has over them and what `foot`
 * has under them. On a narrow screen it is a row at the foot of the page, whose last button,
 * `more`, opens the other sections and the slot `foot`.
 */
@customElement('mg-navigation')
export class Navigation extends MgElement {
  static override styles = [
    base,
    overlay,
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
      }
      slot[name='foot'] {
        display: block;
        margin-block-start: auto;
      }
      a,
      .more {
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
      .more {
        border: 0;
        background: transparent;
        cursor: pointer;
      }
      :is(a, .more):hover,
      :host([show='hover']) a:last-of-type {
        color: var(--mg-bar-strong);
      }
      :is(a, .more):active,
      :host([show='pressed']) a:last-of-type {
        transform: scale(0.98);
      }
      :is(a, .more):focus-visible,
      :host([show='focus']) a:last-of-type {
        outline: var(--stroke-focus) solid var(--mg-bar-text);
      }
      a.on {
        background: var(--mg-bar-selected-surface);
        color: var(--mg-bar-selected-text);
      }
      a.on::before {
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
        mg-logo {
          display: none;
        }
        /* Beside the icon, which has its name under it. */
        nav > a b {
          position: absolute;
          inset-block-start: var(--space-4);
          inset-inline-start: calc(50% + var(--space-12));
        }
        nav > :is(a, .more) {
          flex: 1 1 0;
          flex-direction: column;
          justify-content: center;
          gap: var(--space-2);
          min-inline-size: 0;
          padding: var(--space-4) var(--space-2);
          font: var(--font-size-label);
        }
        nav > a.on::before {
          inset: calc(var(--space-4) * -1) var(--space-16) auto;
          inline-size: auto;
          block-size: var(--space-4);
        }
      }
      .over {
        position: fixed;
        inset: auto var(--space-8) calc(var(--frame-bar-collapsed) + var(--space-16)) auto;
        inline-size: var(--frame-bar-expanded);
        max-block-size: calc(100dvh - var(--frame-bar-collapsed) - var(--space-32));
        margin: 0;
        padding: var(--space-8);
        background: var(--mg-bar-surface);
        color: var(--mg-bar-text);
      }
    `,
  ];

  @property() label = '';
  @property() value = '';
  /** The name of the button of the rest; without it there is none. */
  @property() more = '';
  /** The section from which the person came to one of the rest (MG-REQ-1421.3). */
  @property() from = '';
  @property({ attribute: false }) places: readonly Place[] = [];
  @query('.over') private readonly rest!: HTMLElement | null;
  readonly #narrow = new Narrow(this);

  readonly #toggle = (): void => {
    this.rest?.togglePopover();
  };

  readonly #picked = (): void => {
    this.rest?.hidePopover();
  };

  #places(places: readonly Place[], on: string): TemplateResult[] {
    return places.map(
      (place) =>
        html`<a
          class=${place.value === on ? 'on' : ''}
          href=${place.href}
          aria-current=${place.value === this.value ? 'page' : place.value === on ? 'true' : nothing}
          @click=${this.#picked}
          ><mg-icon size="20" name=${place.icon}></mg-icon><span>${place.label}</span>${
            place.count === undefined
              ? nothing
              : html`<b aria-hidden="true">${place.count}</b>
                  <span class="hidden">${place.counted}</span>`
          }</a
        >`,
    );
  }

  #row(): TemplateResult {
    const rest = this.places.filter((place) => place.rest === true);
    const on = rest.some((place) => place.value === this.value) ? this.from : this.value;
    return html`<nav aria-label=${this.label}>
      ${this.#places(
        this.places.filter((place) => place.rest !== true),
        on,
      )}
      <button class="more" type="button" @click=${this.#toggle}>
        <mg-icon size="20" name="ellipsis"></mg-icon><span>${this.more}</span>
      </button>
      <div class="over" popover aria-label=${this.more}>
        ${this.#places(rest, this.value)}<slot name="foot" @click=${this.#picked}></slot>
      </div>
    </nav>`;
  }

  override render() {
    if (this.#narrow.is && this.more !== '') return this.#row();
    return html`<nav aria-label=${this.label}>
      <mg-logo named bar></mg-logo>
      <slot name="head"></slot>
      ${this.#places(this.places, this.value)}<slot name="foot"></slot>
    </nav>`;
  }
}
