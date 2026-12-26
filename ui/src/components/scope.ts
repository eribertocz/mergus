import { css, html, nothing } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { moment, relative } from '../text/formats';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import './button';
import './menu';

/** An environment of the project, with the time of its last publication. */
export interface Environment {
  readonly name: string;
  /** `null` is one that never published. */
  readonly published_at: string | null;
}

/** What `mg-scope` says when the person picks another. */
export interface Scoped {
  readonly environment?: string;
  readonly at?: string;
}

const PROD = 'prod';

/**
 * What the screen looks at: the environment, when the project has more than one, and the time,
 * when it is not now (MG-REQ-1442.1). `prod` has a color, an icon and its name.
 */
@customElement('mg-scope')
export class Scope extends MgElement {
  static override styles = [
    base,
    css`
      div {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--space-8);
      }
    `,
  ];

  @property({ attribute: false }) environments: readonly Environment[] = [];
  @property() environment = '';
  /** The time shown, in the form of ISO 8601; empty is now. */
  @property() at = '';

  #note({ published_at: published }: Environment): string {
    if (published === null) return text('scope-unpublished');
    const time = new Date(published);
    return text('scope-published', { time: moment(time), ago: relative(time) });
  }

  override render() {
    const time = new Date(this.at);
    return html`<div>
      ${
        Number.isNaN(time.getTime())
          ? nothing
          : html`<mg-button
              icon="undo-2"
              @click=${() => {
                this.changed({ at: '' } satisfies Scoped);
              }}
              >${text('scope-past', { time: moment(time) })}</mg-button
            >`
      }
      ${
        this.environments.length < 2
          ? nothing
          : html`<mg-menu
              named
              label=${this.environment}
              icon=${this.environment === PROD ? 'globe' : 'layers'}
              kind=${this.environment === PROD ? 'marked' : 'quiet'}
              value=${this.environment}
              .choices=${this.environments.map((one) => ({
                value: one.name,
                label: one.name,
                note: this.#note(one),
              }))}
              @mg-change=${(event: CustomEvent<string>) => {
                event.stopPropagation();
                this.changed({ environment: event.detail } satisfies Scoped);
              }}
            ></mg-menu>`
      }
    </div>`;
  }
}
