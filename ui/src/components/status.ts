import { css, html } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import type { IconName } from './icons';
import './icon';

export type State = 'ok' | 'failed' | 'warning' | 'running' | 'waiting' | 'unknown';

/** The icon of each state: a color is never its only sign (MG-REQ-1455.6). */
export const STATE_ICONS: Readonly<Record<State, IconName>> = {
  ok: 'circle-check',
  failed: 'circle-x',
  warning: 'triangle-alert',
  running: 'loader-circle',
  waiting: 'clock',
  unknown: 'circle-help',
};

const words = (state: State): string => {
  switch (state) {
    case 'ok':
      return text('state-ok');
    case 'failed':
      return text('state-failed');
    case 'warning':
      return text('state-warning');
    case 'running':
      return text('state-running');
    case 'waiting':
      return text('state-waiting');
    case 'unknown':
      return text('state-unknown');
  }
};

/** How something is, with its icon, its word and its color. The slot replaces the word. */
@customElement('mg-status')
export class Status extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: inline-flex;
      }
      span {
        display: inline-flex;
        align-items: center;
        gap: var(--space-4);
        padding: var(--space-2) var(--space-8);
        border-radius: var(--radius-full);
        background: var(--color-chip-drill-surface);
        color: var(--color-chip-drill-text);
        font: var(--font-size-label);
      }
      :host([state='ok']) span {
        background: var(--color-positive-surface);
        color: var(--color-positive);
      }
      :host([state='failed']) span {
        background: var(--color-negative-surface);
        color: var(--color-negative);
      }
      :host([state='warning']) span {
        background: var(--color-warning-surface);
        color: var(--color-warning);
      }
    `,
  ];

  @property({ reflect: true }) state: State = 'unknown';

  override render() {
    return html`<span
      ><mg-icon name=${STATE_ICONS[this.state]} ?turning=${this.state === 'running'}></mg-icon
      ><slot>${words(this.state)}</slot></span
    >`;
  }
}
