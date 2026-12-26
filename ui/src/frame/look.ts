import { css, html, nothing, type TemplateResult } from 'lit';
import { customElement, property } from 'lit/decorators.js';
import { live } from 'lit/directives/live.js';
import { base, type Choice, MgElement } from '../components/base';
import { text } from '../text/messages';
import type { Preferences } from '../tokens/preferences';
import '../components/select';

/** Where the person picks theme, density and language (MG-REQ-1439.4). It says what they pick. */
@customElement('mg-look')
export class Look extends MgElement {
  static override styles = [
    base,
    css`
      div {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(var(--logo-width), 1fr));
        gap: var(--space-16);
      }
    `,
  ];

  @property({ attribute: false }) preferences: Preferences | undefined;

  #select(label: string, name: keyof Preferences, choices: readonly Choice[]): TemplateResult {
    return html`<mg-select
      data-preference=${name}
      label=${label}
      .choices=${choices}
      .value=${live(this.preferences?.[name] ?? '')}
      @mg-change=${(event: CustomEvent<string>) => {
        event.stopPropagation();
        this.changed({ [name]: event.detail });
      }}
    ></mg-select>`;
  }

  override render() {
    if (this.preferences === undefined) return nothing;
    const system = { value: 'system', label: text('catalog-system') };
    return html`<div>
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
}
