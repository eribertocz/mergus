import { css, html, nothing, type TemplateResult } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { base, type Choice, MgElement } from '../components/base';
import { text } from '../text/messages';
import { choose, type Preferences } from '../tokens/preferences';
import { controls } from './controls';
import { data } from './data';
import { overs } from './overs';

/** A component of the catalog: its name for the pictures, its title and its states. */
export interface Entry {
  readonly name: string;
  readonly title: string;
  readonly states: readonly (readonly [string, TemplateResult])[];
}

/**
 * The catalog of components (MG-REQ-1455.2): each one once, in all its states. It is in the
 * place of a host, so it is here that the person picks theme, density and language.
 */
@customElement('mg-catalog')
export class Catalog extends MgElement {
  static override styles = [
    base,
    css`
      main {
        display: grid;
        gap: var(--space-24);
        max-inline-size: var(--breakpoint-computer);
        margin-inline: auto;
        padding: var(--space-32) var(--space-16) var(--space-48);
      }
      .preferences {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(var(--logo-width), 1fr));
        gap: var(--space-16);
      }
      .states {
        display: grid;
        grid-template-columns: repeat(
          auto-fill,
          minmax(min(100%, calc(var(--size-class-small-width) + var(--space-48))), 1fr)
        );
        gap: var(--space-24) var(--space-16);
        align-items: start;
      }
      .states.wide {
        grid-template-columns: minmax(0, 1fr);
      }
      /* Between neighbors there is room for the rings of the focus of both. */
      .row,
      .stack {
        display: flex;
        flex-wrap: wrap;
        gap: var(--space-12);
      }
      .stack {
        flex-direction: column;
        flex-wrap: nowrap;
      }
      .bar {
        padding: var(--space-16);
        background: var(--mg-bar-surface);
        color: var(--mg-bar-strong);
      }
      h3 {
        margin: 0 0 var(--space-8);
        font: var(--font-size-label);
        color: var(--color-text-dimmed);
      }
    `,
  ];

  @property({ attribute: false }) preferences: Preferences | undefined;

  #pick(change: Partial<Preferences>): void {
    if (this.preferences === undefined) return;
    this.preferences = { ...this.preferences, ...change };
    choose(this.preferences);
  }

  #select(label: string, name: keyof Preferences, choices: readonly Choice[]): TemplateResult {
    return html`<mg-select
      data-preference=${name}
      label=${label}
      .choices=${choices}
      .value=${this.preferences?.[name] ?? ''}
      @mg-change=${(event: CustomEvent<string>) => {
        this.#pick({ [name]: event.detail });
      }}
    ></mg-select>`;
  }

  #preferences(): TemplateResult {
    const system = { value: 'system', label: text('catalog-system') };
    return html`<div class="preferences">
      ${this.#select(text('catalog-theme'), 'theme', [
        system,
        { value: 'light', label: text('catalog-light') },
        { value: 'dark', label: text('catalog-dark') },
        { value: 'high-contrast-light', label: text('catalog-high-contrast-light') },
        { value: 'high-contrast-dark', label: text('catalog-high-contrast-dark') },
      ])}
      ${this.#select(text('catalog-density'), 'density', [
        { value: 'comfortable', label: text('catalog-comfortable') },
        { value: 'compact', label: text('catalog-compact') },
      ])}
      ${this.#select(text('catalog-language'), 'language', [
        system,
        { value: 'en', label: text('catalog-english') },
        { value: 'es', label: text('catalog-spanish') },
      ])}
    </div>`;
  }

  override render() {
    if (this.preferences === undefined) return nothing;
    const wide = new Set(['notice', 'table', 'code', 'page-header', 'navigation']);
    return html`<main>
      <mg-page-header heading=${text('catalog-title')}>${text('catalog-text')}</mg-page-header>
      ${this.#preferences()}
      ${[...controls(), ...data(), ...overs()].map(
        (entry) =>
          html`<mg-panel heading=${entry.title} data-picture=${entry.name}>
            <div class="states ${wide.has(entry.name) ? 'wide' : ''}">
              ${entry.states.map(
                ([title, state]) =>
                  html`<div>
                    <h3>${title}</h3>
                    ${state}
                  </div>`,
              )}
            </div>
          </mg-panel>`,
      )}
    </main>`;
  }
}
