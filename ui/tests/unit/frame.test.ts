import { describe, expect, test } from 'vitest';
import { exists, follow, formatAddress, parseAddress, tokenOf } from '../../src/frame/address';
import type { Manifest } from '../../src/frame/manifest';
import { Events } from '../../src/frame/events';
import { Relay } from '../../src/frame/relay';
import { idOfName, parseReference, reference } from '../../src/messages/reference';
import { formatRoute, parseRoute } from '../../src/messages/route';
import { name, rank } from '../../src/search/match';
import { moment, relative, setFormats, universal } from '../../src/text/formats';
import { search } from '../server/examples';
import { document } from './sources';

const MANIFEST = document(
  'contracts/ceyx/examples/ceyx.ui_manifest/two_pieces.json',
) as unknown as Manifest;

describe('mg_req_1441', () => {
  test('mg_req_1441_piece_messages_validated: a reference has the id of its object', async () => {
    expect(await idOfName('gold.orders-1_a')).toBe('gold.orders-1_a');
    expect(await idOfName('a b~\u00f1')).toBe('a~20b~7E~C3~B1');
    expect([await idOfName('.'), await idOfName('..')]).toEqual(['~2E', '~2E~2E']);
    const long = await idOfName('\u00f1'.repeat(30));
    expect(long).toMatch(/^~sha256-[0-9a-f]{64}$/);
    expect(parseReference(reference('model', 'mdl_1'))).toEqual({
      module: 'mergus',
      kind: 'model',
      id: 'mdl_1',
    });
    for (const text of ['https://a.b/c', 'ornis:mergus/model/', 'ornis:mergus/model/a/b', 'x']) {
      expect(parseReference(text), text).toBeUndefined();
    }
  });
});

describe('mg_req_1442', () => {
  test('mg_req_1442_frame_links_search_and_states: an address says all that is shown', () => {
    const text =
      '#/runs/0194?env=prod&at=2026-12-01T00%3A00%3A00Z&a=1&b=x+y&panel=ornis%3Aa%2Fb%2Fc';
    const address = parseAddress(text);
    expect(address).toEqual({
      piece: 'runs',
      route: {
        path: '/0194',
        environment: 'prod',
        at: '2026-12-01T00:00:00Z',
        filters: { a: '1', b: 'x y' },
      },
      panel: 'ornis:a/b/c',
    });
    if (address !== undefined) expect(formatAddress(address)).toBe(text);
    expect(formatAddress({ piece: 'home', route: parseRoute('/'), panel: '' })).toBe('#/home');
    expect(parseAddress('#something')).toBeUndefined();
    // The order in which the filters were set is not in the address.
    const route = parseRoute('/?b=2&a=1&c=');
    expect(formatRoute(route)).toBe('/?a=1&b=2');
  });

  test('mg_req_1442_frame_links_search_and_states: a reference leads to its screen', () => {
    const run = follow(MANIFEST, 'ornis:mergus/run/0194');
    const own = { ...MANIFEST, module: 'mergus' };
    expect(run).toBeUndefined();
    expect(follow(own, 'ornis:mergus/run/0194')?.path).toBe('/0194');
    expect(follow(own, 'ornis:mergus/unknown/0194')).toBeUndefined();
    const at = (hash: string): boolean => {
      const address = parseAddress(hash);
      return address !== undefined && exists(MANIFEST, address);
    };
    expect([at('#/runs'), at('#/runs/1'), at('#/runs/1/2'), at('#/other')]).toEqual([
      true,
      true,
      false,
      false,
    ]);
    expect(tokenOf('#0123456789abcdef_-')).toBe('0123456789abcdef_-');
    expect(tokenOf('#/runs/0123456789abcdef')).toBeUndefined();
  });

  test('mg_req_1442_frame_links_search_and_states: the search forgives one typing error', () => {
    const at = (asked: string, found: string) => rank(name(asked), name(found));
    expect(at('orders', 'Orders')).toBe(0);
    expect(at('ord', 'orders_daily')).toBe(1);
    expect(at('daily', 'orders_daily')).toBe(2);
    expect(at('daily ord', 'orders_daily')).toBe(2);
    // One letter changed, less, more, and two swapped.
    for (const asked of ['ordars', 'oders', 'ordders', 'odrers', 'orfer']) {
      expect(at(asked, 'orders_daily'), asked).toBe(3);
    }
    expect(at('ordxxs', 'orders')).toBeUndefined();
    expect(at('odr', 'orders')).toBeUndefined();
    expect(at('', 'orders')).toBeUndefined();
    expect(at('ejecucion', 'Ejecuci\u00f3n')).toBe(0);
    expect(at('ano', 'a\u00f1o')).toBeUndefined();
  });

  test('mg_req_1442_frame_links_search_and_states: it is fast with 10,000 models', () => {
    for (const asked of ['orders', 'oders joined', 'orders_clean_8000', 'nothing like it']) {
      search(asked);
      const from = performance.now();
      const found = search(asked);
      expect(performance.now() - from, asked).toBeLessThan(100);
      expect(found.length).toBeLessThanOrEqual(20);
    }
    expect(search('orders_clean_8000')[0]?.title).toBe('orders_clean_8000');
    expect(search('oders')[0]?.title).toContain('orders');
  });

  test('mg_req_1442_frame_links_search_and_states: times are of the project', () => {
    setFormats({ locale: 'en-US', zone: 'America/Lima' });
    // Some versions of the browser's data write a narrow space here.
    const plain = (text: string): string => text.replace(/\s/g, ' ');
    const now = new Date('2026-12-26T15:00:00Z');
    const time = new Date('2026-12-26T02:30:00Z');
    expect(plain(moment(time, now))).toBe('Dec 25, 9:30 PM');
    expect(plain(moment(new Date('2025-06-01T12:00:00Z'), now))).toBe('Jun 1, 2025, 7:00 AM');
    expect(universal(time)).toBe('2026-12-26 02:30 UTC');
    expect(relative(time, now)).toBe('12 hours ago');
    expect(relative(new Date(now.getTime() - 5000), now)).toBe('now');
    expect(relative(new Date(now.getTime() + 90_000), now)).toBe('in 1 minute');
    setFormats({ locale: '', zone: 'UTC' });
  });
});

describe('mg_req_1403', () => {
  test('mg_req_1403_piece_isolation_and_budgets: a piece reaches only what it declares', () => {
    const relay = new Relay(
      'api',
      MANIFEST.backend.paths,
      new Events('api', () => undefined),
      () => undefined,
    );
    const get = (path: string, ...names: string[]) =>
      relay.find({
        method: 'GET',
        path,
        query: names.map((one) => ({ name: one, value: '1' })),
      })?.template;
    expect(get('/runs', 'status')).toBe('/runs');
    expect(get('/runs/1')).toBe('/runs/{run}');
    expect(get('/runs/a%20b')).toBe('/runs/{run}');
    const refused = [
      '/models',
      '/runs/',
      '/runs/1/other',
      '/runs/..',
      '/runs/%2e%2e',
      '/runs/a%2Fb',
      '/runs/a%5Cb',
      '/runs/a\\b',
      '/runs/%00',
      '/runs/%',
      '/runs?status=1',
      '/runs#a',
      '//runs',
      'https://other.invalid/runs',
      'runs',
    ];
    expect(refused.filter((path) => get(path) !== undefined)).toEqual([]);
    expect(get('/runs', 'other')).toBeUndefined();
    expect(relay.find({ method: 'DELETE', path: '/runs' })).toBeUndefined();
    expect(relay.find({ method: 'DELETE', path: '/runs/1' })).toBeDefined();
  });
});
