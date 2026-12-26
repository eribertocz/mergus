import { FluentNumber } from '@fluent/bundle';
import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import { place } from './place';

/** How far something is, from 0 to 100; without a `value`, that it goes on. */
@customElement('mg-progress')
export class Progress extends MgElement {
  static override styles = [
    base,
    css`
      p {
        display: flex;
        justify-content: space-between;
        margin: 0 0 var(--space-4);
        font: var(--font-size-label);
        font-variant-numeric: tabular-nums;
      }
      .track {
        overflow: hidden;
        block-size: var(--space-8);
        border-radius: var(--radius-full);
        background: var(--color-skeleton);
      }
      .bar {
        block-size: 100%;
        border-radius: inherit;
        background: var(--color-action);
        transform-origin: 0 50%;
        transition: transform var(--duration-open) var(--easing-move);
      }
      .running {
        inline-size: 30%;
        animation: pass calc(var(--duration-open) * 8) var(--easing-move) infinite;
      }
      @keyframes pass {
        from {
          transform: translateX(-100%);
        }
        to {
          transform: translateX(340%);
        }
      }
    `,
  ];

  @property() label = '';
  @property({ type: Number }) value: number | undefined;

  override render() {
    const value = this.value;
    const known = value !== undefined;
    return html`<p>
        <span>${this.label}</span>
        <span
          >${known ? text('progress', { done: new FluentNumber(value / 100, { style: 'percent' }) }) : text('state-running')}</span
        >
      </p>
      <div
        class="track"
        role="progressbar"
        aria-label=${this.label}
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow=${known ? value : nothing}
      >
        <div
          class="bar ${known ? '' : 'running'}"
          ${place(known ? { transform: `scaleX(${value / 100})` } : {})}
        ></div>
      </div>`;
  }
}
