/** The part of the catalog that is around the content of a screen, or over it. */
import { html, type TemplateResult } from 'lit';
import type { Place } from '../frame/navigation';
import { text } from '../text/messages';
import type { Entry } from './catalog';

type Opens = HTMLElement & { open: boolean };

/** Opens or closes the element `selector` next to the button that was pressed. */
function set(selector: string, open: boolean): (event: Event) => void {
  return (event) => {
    const root = (event.currentTarget as HTMLElement).getRootNode() as ShadowRoot;
    const found = root.querySelector<Opens>(selector);
    if (found !== null) found.open = open;
  };
}

function overPage(): Entry {
  const orders = text('sample-orders');
  const question = html`
    <mg-button id="open-dialog" @click=${set('#dialog', true)}
      >${text('sample-open-dialog')}</mg-button
    >
    <mg-dialog id="dialog" heading=${text('sample-delete-title')}>
      ${text('sample-delete-text')}
      <mg-button slot="actions" @click=${set('#dialog', false)}>${text('sample-cancel')}</mg-button>
      <mg-button slot="actions" kind="danger" @click=${set('#dialog', false)}
        >${text('sample-delete')}</mg-button
      >
    </mg-dialog>
  `;
  const side = html`
    <mg-button id="open-side" @click=${set('#side', true)}>${text('sample-open-side')}</mg-button>
    <mg-dialog id="side" side heading=${orders}>${text('sample-side-text')}</mg-dialog>
  `;
  const toast = html`
    <mg-button id="open-toast" @click=${set('#toast', true)}
      >${text('sample-open-toast')}</mg-button
    >
    <mg-toast id="toast"
      >${text('sample-saved')}<mg-button slot="action" icon="undo-2" @click=${set('#toast', false)}
        >${text('sample-undo')}</mg-button
      ></mg-toast
    >
  `;
  const menu = html`<mg-menu
    id="menu"
    label=${text('sample-more')}
    .choices=${[
      { value: 'refresh', label: text('sample-refresh') },
      { value: 'delete', label: text('sample-delete'), disabled: true },
    ]}
  ></mg-menu>`;
  return {
    name: 'over',
    title: text('catalog-overs'),
    states: [
      [text('sample-open-dialog'), question],
      [text('sample-open-side'), side],
      [text('sample-open-toast'), toast],
      [text('sample-more'), menu],
    ],
  };
}

function navigation(): Entry {
  const places: readonly Place[] = [
    { value: 'home', label: text('sample-home'), icon: 'heart-pulse', href: '#home' },
    { value: 'flow', label: text('sample-flow'), icon: 'workflow', href: '#flow' },
    { value: 'runs', label: text('sample-runs'), icon: 'chart-gantt', href: '#runs' },
    {
      value: 'incidents',
      label: text('sample-incidents'),
      icon: 'triangle-exclamation-point',
      href: '#incidents',
      count: 2,
      counted: text('frame-open', { count: 2 }),
    },
  ];
  const bar = (show: string): TemplateResult =>
    html`<mg-navigation
      show=${show}
      label=${`${text('sample-sections')} ${show}`}
      value="home"
      .places=${places}
    ></mg-navigation>`;
  return {
    name: 'navigation',
    title: text('catalog-navigations'),
    states: [
      [text('catalog-rest'), bar('')],
      [text('catalog-hover'), bar('hover')],
      [text('catalog-focus'), bar('focus')],
    ],
  };
}

function logos(): Entry {
  return {
    name: 'logo',
    title: text('catalog-logos'),
    states: [
      [text('catalog-rest'), html`<mg-logo named large></mg-logo>`],
      [text('catalog-large'), html`<mg-logo large></mg-logo>`],
      [text('catalog-small'), html`<mg-logo></mg-logo>`],
      [text('catalog-on-bar'), html`<div class="bar"><mg-logo named bar large></mg-logo></div>`],
    ],
  };
}

export const overs = (): Entry[] => [
  {
    name: 'page-header',
    title: text('catalog-headers'),
    states: [
      [
        text('catalog-rest'),
        html`<mg-page-header heading=${text('sample-stored-data')}
          >${text('sample-header-text')}<mg-button slot="action" kind="primary" icon="plus"
            >${text('sample-add')}</mg-button
          ></mg-page-header
        >`,
      ],
    ],
  },
  overPage(),
  navigation(),
  logos(),
];
