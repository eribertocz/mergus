import { css, html } from 'lit';
import { customElement, property, state } from 'lit/decorators.js';
import { moment, relative, universal } from '../text/formats';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import './unknown';

const MINUTE = 60_000;

/**
 * A time, in the time zone of the project, with how long ago it was. A press shows it in UTC
 * (MG-REQ-1442.5). Without a `value` it says that the time is not known, and why.
 */
@customElement('mg-time')
export class Time extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: inline-block;
        max-inline-size: 100%;
      }
      button {
        max-inline-size: 100%;
        overflow: hidden;
        text-overflow: ellipsis;
        min-block-size: var(--mg-control);
        padding: 0;
        border: 0;
        border-radius: var(--radius-mark);
        background: transparent;
        font-variant-numeric: tabular-nums;
        text-align: start;
        cursor: pointer;
      }
      button:hover,
      :host([show='hover']) button {
        text-decoration: underline;
        text-underline-offset: var(--space-4);
      }
      small {
        font: inherit;
        color: var(--color-text-dimmed);
      }
    `,
  ];

  /** The time in the form of ISO 8601. */
  @property() value = '';
  /** Why it is not known. */
  @property() reason = '';
  @state() private utc = false;
  #timer: ReturnType<typeof setInterval> | undefined;

  override connectedCallback(): void {
    super.connectedCallback();
    this.#timer = setInterval(() => {
      this.requestUpdate();
    }, MINUTE);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    clearInterval(this.#timer);
  }

  readonly #turn = (): void => {
    this.utc = !this.utc;
  };

  override render() {
    const time = new Date(this.value);
    if (Number.isNaN(time.getTime())) {
      return html`<mg-unknown reason=${this.reason}></mg-unknown>`;
    }
    return html`<button
      class="control"
      type="button"
      title=${text(this.utc ? 'time-project' : 'time-utc')}
      @click=${this.#turn}
    >
      <time datetime=${this.value}>${this.utc ? universal(time) : moment(time)}</time>
      <small>${relative(time)}</small>
    </button>`;
  }
}
