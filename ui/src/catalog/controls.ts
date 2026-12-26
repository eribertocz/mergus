/** The controls of the catalog: what a person presses, writes or picks. */
import { html, type TemplateResult } from 'lit';
import { text } from '../text/messages';
import type { Entry } from './catalog';

type Show = 'hover' | 'focus' | 'pressed' | '';

/** The states a pointer or a key gives, drawn by `draw`. */
function pointed(
  draw: (show: Show) => TemplateResult,
): readonly (readonly [string, TemplateResult])[] {
  return [
    [text('catalog-rest'), draw('')],
    [text('catalog-hover'), draw('hover')],
    [text('catalog-focus'), draw('focus')],
    [text('catalog-pressed'), draw('pressed')],
  ];
}

function buttons(): Entry {
  const row = (show: Show, disabled = false, busy = false): TemplateResult => html`
    <div class="row">
      <mg-button kind="primary" show=${show} ?disabled=${disabled} ?busy=${busy}
        >${text('sample-save')}</mg-button
      >
      <mg-button show=${show} ?disabled=${disabled} ?busy=${busy}
        >${text('sample-cancel')}</mg-button
      >
      <mg-button kind="danger" show=${show} ?disabled=${disabled} ?busy=${busy}
        >${text('sample-delete')}</mg-button
      >
      <mg-button
        kind="plain"
        icon="refresh-cw"
        only
        show=${show}
        ?disabled=${disabled}
        ?busy=${busy}
        >${text('sample-refresh')}</mg-button
      >
    </div>
  `;
  return {
    name: 'button',
    title: text('catalog-buttons'),
    states: [
      ...pointed(row),
      [text('catalog-disabled'), row('', true)],
      [text('catalog-loading'), row('', false, true)],
    ],
  };
}

function fields(): Entry {
  const field = (show: Show, disabled = false, error = ''): TemplateResult =>
    html`<mg-field
      show=${show}
      label=${text('sample-name')}
      hint=${text('sample-name-hint')}
      value="orders"
      error=${error}
      ?disabled=${disabled}
    ></mg-field>`;
  return {
    name: 'field',
    title: text('catalog-fields'),
    states: [
      ...pointed(field).slice(0, 3),
      [text('catalog-disabled'), field('', true)],
      [text('catalog-error'), field('', false, text('sample-name-error'))],
    ],
  };
}

function selects(): Entry {
  const choices = [
    { value: 'day', label: text('sample-every-day') },
    { value: 'hour', label: text('sample-every-hour') },
  ];
  const select = (show: Show, disabled = false, error = ''): TemplateResult =>
    html`<mg-select
      show=${show}
      label=${text('sample-every')}
      value="day"
      .choices=${choices}
      error=${error}
      ?disabled=${disabled}
    ></mg-select>`;
  return {
    name: 'select',
    title: text('catalog-selects'),
    states: [
      ...pointed(select).slice(0, 3),
      [text('catalog-disabled'), select('', true)],
      [text('catalog-error'), select('', false, text('sample-every-error'))],
    ],
  };
}

function boxes(): Entry {
  const both = (show: Show, checked = false, disabled = false): TemplateResult => html`
    <div class="stack">
      <mg-checkbox
        show=${show}
        label=${text('sample-personal')}
        ?checked=${checked}
        ?disabled=${disabled}
      ></mg-checkbox>
      <mg-checkbox
        now
        show=${show}
        label=${text('sample-paused')}
        ?checked=${checked}
        ?disabled=${disabled}
      ></mg-checkbox>
    </div>
  `;
  return {
    name: 'checkbox',
    title: text('catalog-boxes'),
    states: [
      ...pointed(both),
      [text('catalog-chosen'), both('', true)],
      [text('catalog-disabled'), both('', true, true)],
      [
        text('catalog-error'),
        html`<mg-checkbox
          label=${text('sample-personal')}
          error=${text('sample-personal-error')}
        ></mg-checkbox>`,
      ],
    ],
  };
}

function tabs(): Entry {
  const choices = (disabled: boolean) => [
    { value: 'rows', label: text('sample-rows') },
    { value: 'quality', label: text('sample-quality') },
    { value: 'versions', label: text('sample-versions'), disabled },
  ];
  const both = (show: Show, disabled = false): TemplateResult => html`
    <div class="stack">
      <mg-tabs
        show=${show}
        label=${text('sample-orders')}
        value="rows"
        .choices=${choices(disabled)}
      ></mg-tabs>
      <mg-tabs
        compact
        show=${show}
        label=${text('sample-orders')}
        value="quality"
        .choices=${choices(disabled)}
      ></mg-tabs>
    </div>
  `;
  return {
    name: 'tabs',
    title: text('catalog-tabs'),
    states: [...pointed(both), [text('catalog-disabled'), both('', true)]],
  };
}

export const controls = (): Entry[] => [buttons(), fields(), selects(), boxes(), tabs()];
