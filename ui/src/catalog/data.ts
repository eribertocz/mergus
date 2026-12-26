/** The part of the catalog that shows data, how it is and what is missing. */
import { html, type TemplateResult } from 'lit';
import type { State } from '../components/status';
import type { Column, Order } from '../components/table';
import { language, text } from '../text/messages';
import type { Entry } from './catalog';

interface Sale {
  readonly id: number;
  readonly amount: number;
  readonly state: State;
}

const STATES: readonly State[] = ['ok', 'ok', 'warning', 'ok', 'failed', 'waiting'];

/** As many rows as the longest list a screen has (MG-REQ-1426). */
const SALES: readonly Sale[] = Array.from({ length: 10_000 }, (_, index) => ({
  id: index + 1,
  amount: ((index * 7919) % 100_000) / 10,
  state: STATES[index % STATES.length] ?? 'ok',
}));

const states: readonly State[] = ['ok', 'failed', 'warning', 'running', 'waiting', 'unknown'];

const columns = (): readonly Column<Sale>[] => [
  {
    key: 'id',
    label: text('sample-customer'),
    sorts: true,
    width: 2,
    cell: (sale) => text('sample-customer-number', { number: sale.id }),
  },
  {
    key: 'amount',
    label: text('sample-amount'),
    number: true,
    sorts: true,
    cell: (sale) =>
      new Intl.NumberFormat(language(), { minimumFractionDigits: 2 }).format(sale.amount),
  },
  {
    key: 'state',
    label: text('sample-state'),
    stays: true,
    cell: (sale) => html`<mg-status state=${sale.state}></mg-status>`,
  },
];

/** Sorts the rows of the sample as a page does with the order the table asks for. */
function sort(event: CustomEvent<Order>): void {
  const table = event.currentTarget as HTMLElement & { rows: readonly Sale[]; order: Order };
  const { key, descending } = event.detail;
  const value = (sale: Sale): number => (key === 'amount' ? sale.amount : sale.id);
  const sign = descending ? -1 : 1;
  table.rows = SALES.toSorted((one, other) => sign * (value(one) - value(other)));
  table.order = event.detail;
}

const retry = (slot: string): TemplateResult =>
  html`<mg-button slot=${slot} icon="refresh-cw">${text('sample-retry')}</mg-button>`;

function notices(): Entry {
  return {
    name: 'notice',
    title: text('catalog-notices'),
    states: [
      [
        text('state-failed'),
        html`<mg-notice kind="error" heading=${text('sample-failed')}
          >${text('sample-failed-fix')}${retry('action')}</mg-notice
        >`,
      ],
      [
        text('state-warning'),
        html`<mg-notice kind="warning" heading=${text('sample-late')}
          >${text('sample-late-more')}</mg-notice
        >`,
      ],
      [
        text('state-ok'),
        html`<mg-notice kind="ok" heading=${text('sample-saved')}
          >${text('sample-saved-more')}</mg-notice
        >`,
      ],
      [
        text('catalog-rest'),
        html`<mg-notice heading=${text('sample-info')}>${text('sample-info-more')}</mg-notice>`,
      ],
    ],
  };
}

function waits(): Entry {
  return {
    name: 'progress',
    title: text('catalog-waits'),
    states: [
      [
        text('catalog-loading'),
        html`<mg-progress label=${text('sample-loading-orders')} value="42"></mg-progress>`,
      ],
      [
        text('state-running'),
        html`<mg-progress label=${text('sample-loading-orders')}></mg-progress>`,
      ],
      [text('catalog-rest'), html`<mg-skeleton></mg-skeleton>`],
    ],
  };
}

function panels(): Entry {
  return {
    name: 'panel',
    title: text('catalog-panels'),
    states: [
      [
        text('catalog-rest'),
        html`<mg-panel heading=${text('sample-orders')}
          ><mg-status slot="actions" state="ok"></mg-status>${text('sample-side-text')}</mg-panel
        >`,
      ],
      [text('catalog-loading'), html`<mg-panel heading=${text('sample-orders')} busy></mg-panel>`],
      [
        text('catalog-error'),
        html`<mg-panel heading=${text('sample-orders')} error=${text('sample-failed')}
          ><span slot="fix">${text('sample-failed-fix')}</span>${retry('retry')}</mg-panel
        >`,
      ],
      [
        text('catalog-empty'),
        html`<mg-panel heading=${text('sample-orders')} empty=${text('table-empty')}
          ><span slot="why">${text('table-empty-more')}</span
          ><mg-button slot="first" icon="plus">${text('sample-add')}</mg-button></mg-panel
        >`,
      ],
      [
        text('catalog-stale'),
        html`<mg-panel heading=${text('sample-orders')} .since=${new Date(PAST)}
          >${text('sample-side-text')}</mg-panel
        >`,
      ],
    ],
  };
}

const PAST = '2026-12-01T14:05:00Z';

function times(): Entry {
  return {
    name: 'time',
    title: text('catalog-times'),
    states: [
      [text('catalog-rest'), html`<mg-time value=${PAST}></mg-time>`],
      [text('catalog-hover'), html`<mg-time value=${PAST} show="hover"></mg-time>`],
      [text('state-unknown'), html`<mg-time reason=${text('state-running')}></mg-time>`],
    ],
  };
}

function scopes(): Entry {
  const environments = [
    { name: 'prod', published_at: PAST },
    { name: 'staging', published_at: null },
  ];
  const scope = (environment: string, at = ''): TemplateResult =>
    html`<mg-scope .environments=${environments} environment=${environment} at=${at}></mg-scope>`;
  return {
    name: 'scope',
    title: text('catalog-scopes'),
    states: [
      [
        text('kind-environment'),
        html`<div class="stack">${scope('prod')}${scope('staging')}</div>`,
      ],
      [text('catalog-past'), scope('prod', PAST)],
    ],
  };
}

function tables(): Entry {
  const label = text('sample-orders');
  return {
    name: 'table',
    title: text('catalog-tables'),
    states: [
      [
        text('catalog-rest'),
        html`<mg-table
          label=${label}
          .columns=${columns()}
          .rows=${SALES}
          selected="1"
          @mg-change=${sort}
        ></mg-table>`,
      ],
      [text('catalog-loading'), html`<mg-table label=${label} busy></mg-table>`],
      [text('catalog-empty'), html`<mg-table label=${label}></mg-table>`],
      [
        text('catalog-error'),
        html`<mg-table label=${label} error=${text('sample-failed')}
          ><span slot="fix">${text('sample-failed-fix')}</span>${retry('retry')}</mg-table
        >`,
      ],
    ],
  };
}

function trees(): Entry {
  const branches = [
    {
      value: 'sales',
      label: text('sample-sales'),
      children: [
        { value: 'orders', label: text('sample-orders'), icon: 'table-2' },
        { value: 'invoices', label: text('sample-invoices'), icon: 'table-2' },
      ],
    },
    {
      value: 'people',
      label: text('sample-people'),
      children: [{ value: 'customers', label: text('sample-customer'), icon: 'table-2' }],
    },
  ];
  return {
    name: 'tree',
    title: text('catalog-trees'),
    states: [
      [
        text('catalog-rest'),
        html`<mg-tree
          label=${text('sample-stored')}
          value="orders"
          .branches=${branches}
          .opened=${new Set(['sales'])}
        ></mg-tree>`,
      ],
    ],
  };
}

const CODE = `select customer_id, sum(amount) as total
from {{ ref('orders') }}
group by customer_id`;

export const data = (): Entry[] => [
  {
    name: 'status',
    title: text('catalog-states'),
    states: [
      [
        text('catalog-rest'),
        html`${states.map((state) => html`<mg-status state=${state}></mg-status> `)}`,
      ],
    ],
  },
  notices(),
  {
    name: 'empty',
    title: text('catalog-empties'),
    states: [
      [
        text('state-ok'),
        html`<mg-empty icon="circle-check" heading=${text('sample-no-incidents')}
          >${text('sample-no-incidents-more')}</mg-empty
        >`,
      ],
      [
        text('catalog-empty'),
        html`<mg-empty heading=${text('table-empty')}
          >${text('table-empty-more')}<mg-button slot="action" icon="plus"
            >${text('sample-add')}</mg-button
          ></mg-empty
        >`,
      ],
    ],
  },
  waits(),
  panels(),
  tables(),
  times(),
  scopes(),
  trees(),
  {
    name: 'code',
    title: text('catalog-codes'),
    states: [
      [text('catalog-rest'), html`<mg-code label=${text('sample-file')} .code=${CODE}></mg-code>`],
    ],
  },
];
