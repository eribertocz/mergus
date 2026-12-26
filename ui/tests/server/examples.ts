/** The project of the server of examples: what `/api/v1` answers (`spec/ui/api.md`). */
import { idOfName } from '../../src/messages/reference.ts';
import type { SearchEntry } from '../../src/messages/messages.ts';
import { name, type Name, rank } from '../../src/search/match.ts';

const HOUR = 3_600_000;
const LAYERS = ['clean', 'joined', 'daily', 'weekly'];
const THINGS = [
  'orders',
  'customers',
  'invoices',
  'payments',
  'products',
  'returns',
  'stores',
  'suppliers',
];

/** As many models as the largest project that the UI must keep up with (MG-REQ-1426). */
export const MODELS: readonly string[] = Array.from(
  { length: 10_000 },
  (_, index) =>
    `${THINGS[index % THINGS.length] ?? ''}_${LAYERS[Math.floor(index / 8) % 4] ?? ''}_${index}`,
);
export const RUN = '0194f0aa-1111-7000-8000-000000000001';

let now = '';

/** Sets the time of the examples, for the pictures; empty is that of the clock. */
export function setNow(time: string): void {
  now = time;
}

export const at = (hours: number): string =>
  new Date((now === '' ? Date.now() : Date.parse(now)) - hours * HOUR).toISOString();

export const project = (many: boolean) => ({
  name: 'Corner shop',
  time_zone: 'America/Lima',
  language: 'en',
  environments: [
    { name: 'prod', published_at: at(3) },
    ...(many ? [{ name: 'staging', published_at: null }] : []),
  ],
  capabilities: [],
});

export const runs = () => [
  { run_id: RUN, state: 'running', started_at: at(0), rows: null },
  { run_id: '0194f0aa-1111-7000-8000-000000000002', state: 'failed', started_at: at(2), rows: 0 },
  { run_id: '0194f0aa-1111-7000-8000-000000000003', state: 'ok', started_at: at(26), rows: 48210 },
];

export const status = () => ({
  loaded_at: at(2),
  problems: [{ run: 'ornis:mergus/run/0194f0aa-1111-7000-8000-000000000002' }],
});

const row = async (kind: string, title: string, rows: number) => ({
  name: title,
  reference: `ornis:mergus/${kind}/${await idOfName(title)}`,
  rows,
});
const list = (kind: string, titles: readonly string[]) =>
  Promise.all(titles.map((title, index) => row(kind, title, ((index + 3) * 7919) % 90_000)));

export const lists: Readonly<Record<string, Awaited<ReturnType<typeof list>>>> = {
  models: await list('model', MODELS.slice(0, 200)),
  tables: await list('gold', ['sales_by_day', 'best_customers', 'late_payments']),
  incidents: await list('incident', ['The orders of today did not load']),
  connections: await list('source', ['shop', 'bank', 'post office']),
};

interface Known {
  readonly name: Name;
  readonly entry: SearchEntry;
}
const known = async (kind: string, title: string, summary?: string): Promise<Known> => ({
  name: name(title),
  entry: {
    contract: 'ceyx.search_entry',
    contract_version: '1.0.0',
    reference: `ornis:mergus/${kind}/${await idOfName(title)}`,
    title,
    kind,
    ...(summary === undefined ? {} : { summary }),
    module: 'mergus',
  },
});
const all: readonly Known[] = [
  ...(await Promise.all(['sales_by_day', 'best_customers'].map((one) => known('gold', one)))),
  ...(await Promise.all(['shop', 'bank', 'post office'].map((one) => known('source', one)))),
  await known('column', 'customer_email', 'best_customers'),
  await known('run', RUN, 'Running'),
  await known('incident', 'The orders of today did not load'),
  ...(await Promise.all(MODELS.map((one) => known('model', one)))),
];

/** What `GET /search` answers: the best 20 (CON-24, MG-REQ-1442.3). */
export function search(text: string): readonly SearchEntry[] {
  const asked = name(text);
  return all
    .flatMap(({ name: found, entry }) => {
      const place = rank(asked, found);
      return place === undefined ? [] : [{ place, entry }];
    })
    .toSorted((one, other) => one.place - other.place)
    .slice(0, 20)
    .map(({ entry }) => entry);
}
