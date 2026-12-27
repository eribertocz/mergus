import { expect, type Page, test } from '@playwright/test';
import { reference as port } from '../../playwright.config';
import { server } from './page';

const HOST = `http://127.0.0.1:${port}/`;
const PIECES = [
  ...['connections', 'data', 'flow', 'home', 'incidents', 'models', 'runs', 'settings'],
  'table_detail',
];

interface Reference {
  readonly heard: readonly { readonly kind: string; readonly body: Record<string, unknown> }[];
  readonly faults: readonly unknown[];
  mount(piece: string, change?: Record<string, unknown>): Promise<void>;
  say(kind: string, body: unknown): string;
}

/** Calls `work` with the host of the page. */
async function reference<T>(page: Page, work: (host: Reference) => T): Promise<T> {
  const host = await page.evaluateHandle(
    () => (window as unknown as { reference: Reference }).reference,
  );
  return host.evaluate<T, Reference>(work as never);
}

test('mg_req_1402_pieces_mount_in_reference_host: every piece, as it is', async ({ page }) => {
  const told: string[] = [];
  page.on('console', (message) => {
    if (message.type() === 'error') told.push(message.text());
  });
  await server(page, { reset: true });
  await page.goto(HOST);
  for (const piece of PIECES) {
    const change = piece === 'table_detail' ? '/gold/sales_by_day' : '/';
    await page.evaluate(
      ([id, route]) =>
        (window as unknown as { reference: Reference }).reference.mount(id, { route }),
      [piece, change] as const,
    );
    const frame = page.frames().find((one) => one !== page.mainFrame());
    if (frame === undefined) throw new Error(`${piece} has no frame`);
    // Its look, its language and its typeface are those of this host.
    const root = frame.locator('html');
    await expect(root).toHaveAttribute('data-theme', 'dark');
    await expect(root).toHaveAttribute('data-density', 'compact');
    await expect(root).toHaveAttribute('lang', 'es');
    expect(frame.url()).toMatch(/\/m\/[0-9a-f]{64}\//);
    await expect(frame.locator('mg-panel').first()).toBeVisible();
    await expect(frame.locator('mg-skeleton')).toHaveCount(0);
    await expect(frame.locator('[role="alert"]:has-text("CYX_")')).toHaveCount(0);
  }
  expect(await reference(page, (host) => host.faults)).toEqual([]);
  expect(told).toEqual([]);
});

test('mg_req_1402_pieces_mount_in_reference_host: a piece works as in the mini-host', async ({
  page,
}) => {
  await server(page, { reset: true });
  await page.goto(HOST);
  await reference(page, (host) => host.mount('runs', { route: '/?env=staging' }));
  const frame = page.frameLocator('iframe');
  await expect(frame.getByRole('row')).toHaveCount(4);
  await expect(frame.getByRole('button', { name: 'staging' })).toBeVisible();
  // Another route and another theme come without mounting it again.
  await reference(page, (host) => host.say('route', { route: '/?env=staging&state=failed' }));
  await expect(frame.getByRole('row')).toHaveCount(2);
  await page.evaluate(async () => {
    const tokens = (await (await fetch('/theme?name=light')).json()) as unknown;
    const { reference: host } = window as unknown as { reference: Reference };
    host.say('theme', { theme: 'light', density: 'comfortable', tokens });
  });
  await expect(frame.locator('html')).toHaveAttribute('data-theme', 'light');
  // The question is of the host, and the action goes through its relay.
  await frame.getByRole('button', { name: 'Ejecutar ahora' }).click();
  await expect
    .poll(async () => (await server(page)).asked.at(-1))
    .toMatch(/^POST \/actions\/run \{"idempotency_key":/);
  await frame.locator('body').press('Control+k');
  const kinds = () => reference(page, (host) => host.heard.map(({ kind }) => kind));
  for (const kind of ['ready', 'request', 'confirm', 'notice', 'key']) {
    await expect.poll(kinds).toContain(kind);
  }
  // The stream comes in the parts that the host gives.
  await server(page, { event: 'incident' });
  await expect
    .poll(async () => (await server(page)).asked.filter((one) => one.startsWith('GET /runs?')))
    .toHaveLength(3);
  expect(await reference(page, (host) => host.faults)).toEqual([]);
});

test('mg_req_1402_pieces_mount_in_reference_host: fewer permissions, fewer actions', async ({
  page,
}) => {
  await server(page, { reset: true });
  await page.goto(HOST);
  await reference(page, (host) => host.mount('runs', { permissions: ['view'] }));
  const frame = page.frameLocator('iframe');
  await expect(frame.getByRole('row')).toHaveCount(4);
  await expect(frame.getByRole('button', { name: 'Ejecutar ahora' })).toHaveCount(0);
});
