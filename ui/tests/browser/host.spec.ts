import { createHash } from 'node:crypto';
import { gzipSync } from 'node:zlib';
import { expect, type Frame, type Page, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { check } from '../../scripts/checks';
import type { Manifest } from '../../src/frame/manifest';
import type { Host } from '../../src/piece/host';
import { openApp, question, section, server } from './page';

/** The screen of an example section, whose host the tests use as the section does. */
type Screen = HTMLElement & { host: Host };

/** Sends messages from a piece over its own port, and gives what the host answers. */
async function send(frame: Frame, messages: readonly unknown[], wait = 150): Promise<Message[]> {
  return frame.evaluate(
    async ([all, time]) => {
      const port = (window as unknown as { port: MessagePort }).port;
      const heard: Message[] = [];
      const listen = ({ data }: MessageEvent<Message>): void => {
        heard.push(data);
      };
      port.addEventListener('message', listen);
      for (const message of all) port.postMessage(message);
      await new Promise((go) => setTimeout(go, time));
      port.removeEventListener('message', listen);
      return heard;
    },
    [messages, wait] as const,
  );
}
/** A piece that is stopped leaves the page, with what it was doing. */
const gone = (): Message[] => [];

interface Message {
  readonly kind: string;
  readonly reply_to?: string;
  readonly body: { readonly error?: { code: string; findings?: { code: string }[] } } & Record<
    string,
    unknown
  >;
}

/** Keeps the port that a piece gets, before any code of the piece runs. */
const keepPort = (page: Page): Promise<unknown> =>
  page.addInitScript(() => {
    window.addEventListener('message', (event) => {
      if (event.ports[0] !== undefined) Object.assign(window, { port: event.ports[0] });
    });
  });

const message = (id: string, kind: string, body: unknown, reply?: string) => ({
  contract: 'ceyx.ui_message',
  contract_version: '1.0.0',
  id,
  kind,
  body,
  ...(reply === undefined ? {} : { reply_to: reply }),
});

const codes = (heard: readonly Message[]) =>
  heard.map(({ kind, reply_to: to, body }) => [kind, to, body.error?.code]);

test.beforeEach(async ({ page }) => {
  await keepPort(page);
});

test('mg_req_1403_piece_isolation_and_budgets: a piece has nothing of the page', async ({
  page,
}) => {
  await openApp(page, '#/settings');
  const piece = await section(page, 'settings');
  const frame = page.locator('mg-piece iframe');
  await expect(frame).toHaveAttribute('sandbox', 'allow-scripts');
  expect(await frame.getAttribute('allow')).toBeNull();
  await expect(frame).toHaveAttribute('title', 'Settings');
  await expect(frame).toHaveAttribute('lang', 'en');
  const reach = await piece.evaluate(async () => {
    const tried = async (work: () => unknown): Promise<string> => {
      try {
        await work();
        return 'worked';
      } catch {
        return 'refused';
      }
    };
    return {
      origin: window.origin,
      parent: await tried(() => window.parent.document.title),
      storage: await tried(() => localStorage.length),
      cookies: await tried(() => document.cookie),
      api: await tried(() => fetch('/api/v1/project')),
      page: await tried(() => fetch('/index.html', { mode: 'no-cors' })),
      worker: await tried(
        () =>
          new Promise((done, failed) => {
            const worker = new Worker('data:text/javascript,postMessage(1)');
            worker.onmessage = done;
            worker.onerror = failed;
          }),
      ),
      code: await tried(() => globalThis.eval('1')),
      popup: window.open('about:blank') === null ? 'refused' : 'worked',
    };
  });
  expect(reach).toEqual({
    origin: 'null',
    parent: 'refused',
    storage: 'refused',
    cookies: 'refused',
    api: 'refused',
    page: 'refused',
    worker: 'refused',
    code: 'refused',
    popup: 'refused',
  });
  const answer = await page.request.get('/pieces/mergus/settings/settings/index.html');
  expect(answer.status()).toBe(404);
});

test('mg_req_1403_piece_isolation_and_budgets: a piece loads when it is opened', async ({
  page,
}) => {
  const files: string[] = [];
  page.on('request', (request) => files.push(request.url()));
  await openApp(page);
  await section(page, 'home');
  const of = (id: string) => files.filter((url) => url.includes(`/mergus/${id}/`));
  expect(of('home').length).toBeGreaterThan(0);
  expect(of('runs')).toEqual([]);
  // It draws first within a second, and one that was open is shown again at once.
  const open = async (name: string, id: string): Promise<number> => {
    const from = performance.now();
    await page.getByRole('navigation').getByRole('link', { name }).click();
    await section(page, id);
    return performance.now() - from;
  };
  expect(await open('Runs', 'runs')).toBeLessThan(1000);
  const before = of('home').length;
  expect(await open('Home', 'home')).toBeLessThan(1000);
  expect(of('home').length).toBe(before);
  // Only the last three stay.
  for (const [name, id] of [
    ['Flow', 'flow'],
    ['Stored data', 'data'],
    ['Models', 'models'],
  ] as const) {
    await open(name, id);
  }
  await expect(page.locator('mg-piece')).toHaveCount(3);
});

test('mg_req_1440_pieces_described_by_manifest', async ({ page }) => {
  await openApp(page);
  await section(page, 'home');
  const manifest = (await (await page.request.get('/ceyx.ui_manifest.json')).json()) as Manifest;
  expect(check('ceyx.ui_manifest', manifest)).toEqual([]);
  expect(manifest.module).toBe('mergus');
  expect(manifest.permissions.map(({ name }) => name)).toEqual([
    'view',
    'operate',
    'change',
    'promote',
  ]);
  for (const { title, description } of manifest.permissions) {
    for (const told of [title, description]) {
      expect(told.map(({ language }) => language)).toEqual(['en', 'es']);
    }
  }
  const templates = manifest.backend.paths.map(({ template }) => template);
  expect(templates).toEqual([...new Set(templates)].toSorted());
  expect(templates).toContain('/runs/{run}');
  // A path that no piece asks for is not in it.
  expect(templates).not.toContain('/settings');
  for (const piece of manifest.pieces) {
    expect(piece.permission).toBe('view');
    let size = 0;
    for (const { path, sha256 } of piece.files) {
      const file = readFileSync(new URL(`../../dist-samples/pieces/${path}`, import.meta.url));
      expect(createHash('sha256').update(file).digest('hex'), path).toBe(sha256);
      size += gzipSync(file, { level: 9 }).length;
    }
    expect(piece.budgets).toEqual({ bytes: size, first_draw_ms: 1000 });
    expect(size, piece.id).toBeLessThanOrEqual(300 * 1024);
  }
  // Every file that a piece asks for is one of those it declares, or of its host.
  const asked: string[] = [];
  page.on('response', (response) => {
    if (response.url().includes('/pieces/')) {
      asked.push(response.url());
      expect(response.status(), response.url()).toBe(200);
    }
  });
  await page.goto('/#/runs');
  // A page that writes its own address can end `goto` before the browser is at the new one.
  await page.waitForURL(/#\/runs/);
  await page.reload();
  await section(page, 'runs');
  expect(asked.length).toBeGreaterThan(3);
});

test('mg_req_1441_piece_messages_validated: the host refuses what is not a message', async ({
  page,
}) => {
  await openApp(page, '#/settings');
  const piece = await section(page, 'settings');
  const kit = JSON.parse(
    readFileSync(
      new URL('../../contracts/ceyx/test-kit/ceyx.ui_message/expected.json', import.meta.url),
      'utf8',
    ),
  ) as Record<string, { code: string }>;
  for (const [file, { code }] of Object.entries(kit)) {
    const wrong = JSON.parse(
      readFileSync(
        new URL(`../../contracts/ceyx/test-kit/ceyx.ui_message/${file}`, import.meta.url),
        'utf8',
      ),
    ) as { id: string };
    const [told] = await send(piece, [wrong]);
    expect(told?.reply_to, file).toBe(wrong.id);
    expect(told?.body.error?.code, file).toBe('CYX_HOST_MESSAGE_REFUSED');
    expect(
      told?.body.error?.findings?.map((one) => one.code),
      file,
    ).toContain(code);
  }
  // Eight refusals: nothing was half applied, and the piece goes on.
  await expect(page.locator('mg-toast [popover]')).toBeHidden();
  const [good] = await send(piece, [message('p1', 'request', { method: 'GET', path: '/project' })]);
  expect(good?.kind).toBe('answer');
  // Two more within the minute stop it, and the rest of the page works.
  await send(piece, ['nothing', message('p2', 'start', {})]).catch(gone);
  await expect(page.getByRole('alert')).toContainText('This part did not open');
  await page.getByRole('navigation').getByRole('link', { name: 'Home' }).click();
  await section(page, 'home');
  await page.getByRole('navigation').getByRole('link', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Try again' }).click();
  await section(page, 'settings');
});

test('mg_req_1441_piece_messages_validated: the limits of the channel', async ({ page }) => {
  await openApp(page, '#/settings');
  const piece = await section(page, 'settings');
  const ask = (id: string, body: object) =>
    message(id, 'request', { method: 'GET', path: '/project', ...body });
  expect(
    codes(
      await send(piece, [
        ask('a1', { path: '/unknown' }),
        ask('a2', { path: '/project/%2e%2e/runs' }),
        ask('a3', { method: 'DELETE' }),
        ask('a4', { query: [{ name: 'other', value: '1' }] }),
        ask('a5', { method: 'POST', path: '/actions/run', body: 'a'.repeat(256 * 1024) }),
        message('a6', 'open', { reference: 'https://example.invalid/' }),
      ]),
    ),
  ).toEqual([
    ['failed', 'a1', 'CYX_HOST_REQUEST_REFUSED'],
    ['failed', 'a2', 'CYX_HOST_REQUEST_REFUSED'],
    ['failed', 'a3', 'CYX_HOST_REQUEST_REFUSED'],
    ['failed', 'a4', 'CYX_HOST_REQUEST_REFUSED'],
    ['failed', 'a5', expect.stringMatching(/TOO_LARGE|MESSAGE_REFUSED/)],
    ['failed', 'a6', expect.stringMatching(/REFERENCE_INVALID|MESSAGE_REFUSED/)],
  ]);

  // Eight requests are open at once, and six notices come in a minute.
  await page.reload();
  const again = await section(page, 'settings');
  await expect(again.getByRole('button', { name: 'prod' })).toBeVisible();
  await server(page, { slow: 100 });
  const many = await send(
    again,
    Array.from({ length: 9 }, (_, index) => ask(`b${index}`, {})),
    // A browser opens six connections to a server, so two of the eight come later.
    600,
  );
  expect(codes(many)[0]).toEqual(['failed', 'b8', 'CYX_HOST_TOO_MANY_MESSAGES']);
  expect(many.filter(({ kind }) => kind === 'answer')).toHaveLength(8);
  await server(page, { slow: 0 });
  const notices = await send(
    again,
    Array.from({ length: 7 }, (_, index) =>
      message(`c${index}`, 'notice', { level: 'info', text: `Notice ${index}` }),
    ),
  );
  expect(codes(notices)).toEqual([['failed', 'c6', 'CYX_HOST_TOO_MANY_MESSAGES']]);
  await expect(page.getByText('Notice 5')).toBeVisible();
  // One question at a time.
  const asked = { text: 'Go on?', confirm_label: 'Go on', destructive: false };
  expect(
    codes(await send(again, [message('d1', 'confirm', asked), message('d2', 'confirm', asked)])),
  ).toEqual([['failed', 'd2', 'CYX_HOST_MESSAGE_REFUSED']]);
  // A flood of messages stops the piece.
  await page.getByRole('button', { name: 'Cancel' }).click();
  await send(
    again,
    Array.from({ length: 70 }, (_, index) => message(`e${index}`, 'title', { title: 'Flood' })),
  ).catch(gone);
  await expect(page.getByRole('alert')).toContainText('This part did not open');
});

test('mg_req_1441_piece_messages_validated: a piece that fails says it in its place', async ({
  page,
}) => {
  await page.clock.install();
  await page.route('**/runs/runs-*.js', (route) => route.fulfill({ status: 404 }));
  await openApp(page, '#/runs');
  await page.locator('mg-piece iframe').waitFor({ state: 'attached' });
  await page.waitForTimeout(500);
  await page.clock.fastForward(4000);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.clock.fastForward(1500);
  await expect(page.getByRole('alert')).toContainText('This part did not open');
  await page.unrouteAll();
  await page.getByRole('button', { name: 'Try again' }).click();
  const runs = await section(page, 'runs');
  // A frame that goes to another page is mounted again.
  await runs.evaluate(() => {
    location.reload();
  });
  await expect(page.frameLocator('mg-piece iframe').getByRole('row')).toHaveCount(4);
});

test('mg_req_1441_piece_messages_validated: a route comes without mounting again', async ({
  page,
}) => {
  await openApp(page, '#/runs');
  const runs = await section(page, 'runs');
  await runs.evaluate(() => {
    Object.assign(window, { same: true });
  });
  await page.evaluate(() => {
    location.hash = '#/runs?env=prod&state=failed';
  });
  await expect(runs.getByRole('switch')).toBeChecked();
  await expect(runs.getByRole('row')).toHaveCount(2);
  expect(await runs.evaluate(() => 'same' in window)).toBe(true);
  // The piece refuses what is no message of its host.
  const refused = await runs.evaluate(() => {
    const screen = document.querySelector('sample-runs') as unknown as Screen;
    const { port } = window as unknown as { port: MessagePort };
    for (const data of [{}, 'text', { kind: 'route', body: { route: '/other' } }]) {
      port.dispatchEvent(new MessageEvent('message', { data }));
    }
    return { refused: screen.host.refused, path: screen.host.route.path };
  });
  expect(refused).toEqual({ refused: 3, path: '/' });
});

test('mg_req_1457_pieces_work_inside_the_sandbox: what is not saved is asked', async ({ page }) => {
  await openApp(page, '#/settings');
  const settings = await section(page, 'settings');
  const link = page.getByRole('navigation').getByRole('link', { name: 'Home' });
  const dialog = page.getByRole('dialog', { name: 'What you did not save here is lost.' });
  await settings.getByLabel('Name of the table').fill('orders');
  await link.click();
  await expect(dialog).toBeVisible();
  await question(page).getByRole('button', { name: 'Stay' }).click();
  await expect.poll(() => new URL(page.url()).hash).toBe('#/settings?env=prod');
  await expect(settings.getByLabel('Name of the table')).toHaveValue('orders');
  await link.click();
  await question(page).getByRole('button', { name: 'Leave without saving' }).click();
  await section(page, 'home');
  await page.goBack();
  const again = await section(page, 'settings');
  await expect(again.getByLabel('Name of the table')).toHaveValue('');
  // Nothing of it is in the browser.
  expect(await page.evaluate(() => JSON.stringify(localStorage))).not.toContain('orders');
  // With nothing to lose nobody asks.
  await link.click();
  await section(page, 'home');
  await expect(dialog).toBeHidden();
});

test('mg_req_1457_pieces_work_inside_the_sandbox: copy, files and a typed word', async ({
  page,
  browserName,
}) => {
  await openApp(page, '#/settings');
  const settings = await section(page, 'settings');
  const selected = () => settings.evaluate(() => getSelection()?.toString());
  if (browserName === 'chromium') {
    await settings.getByRole('button', { name: 'Copy' }).click();
    await expect(settings.getByRole('button', { name: 'Copied' })).toBeVisible();
  }
  await settings.evaluate(() => {
    Object.defineProperty(document, 'execCommand', { value: () => false });
  });
  await settings.getByRole('button', { name: /Cop/ }).click();
  await expect(settings.getByText(/The text is selected: press Ctrl\+C/)).toBeVisible();
  expect(await selected()).toContain('mergus add source orders');

  // Where to put a file is text, and never a link or a field for files.
  await expect(settings.getByText(/Put the file in data\/orders\//)).toBeVisible();
  expect(await settings.locator('a, input[type="file"]').count()).toBe(0);

  await settings.getByLabel('Two models read it').fill('orders');
  await settings.getByRole('button', { name: 'Delete' }).click();
  await expect(page.getByRole('dialog', { name: 'Delete the table of orders?' })).toBeVisible();
  // Who asks is plain, and what changes nothing is what Enter presses.
  await expect(question(page).getByText('a part of')).toHaveCount(0);
  await expect(question(page).getByRole('button', { name: 'Cancel' })).toBeFocused();
  await question(page).getByRole('button', { name: 'Delete' }).click();
  await expect
    .poll(async () => (await server(page)).asked.at(-1))
    .toBe('POST /actions/forget {"confirm":"orders"}');
});

test('mg_req_1457_pieces_work_inside_the_sandbox: one stream that loses nothing', async ({
  page,
}) => {
  await openApp(page, '#/runs');
  const runs = await section(page, 'runs');
  const heard = () =>
    runs.evaluate(
      () => (document.querySelector('sample-runs') as unknown as { heard: string[] }).heard,
    );
  const streams = async () => (await server(page)).streams;
  // One stream is for the whole page: the frame, which counts the incidents, and the piece.
  await expect.poll(streams).toBe(1);
  await server(page, { event: 'project_changed' });
  await expect.poll(heard).toEqual(['1']);
  // The stream ends, events come meanwhile, and none is lost or comes twice.
  await server(page, { end: true });
  await server(page, { event: 'incident' });
  await server(page, { event: 'published' });
  await expect.poll(heard).toEqual(['1', '2', '3']);
  expect((await server(page)).asked).toContain('GET /events?after=1');
  // It ends while the piece is hidden, and goes on when it is seen.
  await page.getByRole('navigation').getByRole('link', { name: 'Home' }).click();
  await section(page, 'home');
  await server(page, { event: 'incident' });
  await page.getByRole('navigation').getByRole('link', { name: 'Runs' }).click();
  await expect.poll(heard).toEqual(['1', '2', '3', '4']);
  expect(await streams()).toBe(1);
});
