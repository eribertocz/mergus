import { expect, type Page, test } from '@playwright/test';
import { isEntry } from '../server/check';
import { openApp, question, section, server } from './page';

const FAILED = '0194f0aa-1111-7000-8000-000000000002';

const hash = (page: Page): string => new URL(page.url()).hash;
/** The list of the search: the look of the page has lists of its own. */
const options = (page: Page) => page.getByRole('listbox');
const link = (page: Page, name: string) =>
  page.getByRole('navigation').getByRole('link', { name, exact: true });

test('mg_req_1442_frame_links_search_and_states: the first address opens the session once', async ({
  page,
}) => {
  await openApp(page, '#example-token-of-the-first-address', {}, { session: true });
  await section(page, 'home');
  // The token is in no address, in no history and in no storage.
  expect(page.url()).not.toContain('token');
  expect(await page.evaluate(() => JSON.stringify(localStorage))).not.toContain('token');
  expect((await server(page)).asked[0]).toBe(
    'POST /session {"token":"example-token-of-the-first-address"}',
  );
  await page.reload();
  await section(page, 'home');

  // The same address is no use to another browser: the page says how to get a new one.
  await page.context().clearCookies();
  await page.goto('about:blank');
  await page.goto('/#example-token-of-the-first-address');
  await expect(page.getByText('Press Enter in the terminal')).toBeVisible();
  await expect(page.getByRole('navigation')).toHaveCount(0);
});

test('mg_req_1442_frame_links_search_and_states: a section, the environment and back', async ({
  page,
}) => {
  await openApp(page);
  await section(page, 'home');
  await expect.poll(() => hash(page)).toBe('#/home?env=prod');
  await expect(page).toHaveTitle('Home \u00b7 Corner shop \u00b7 Mergus');
  await expect(link(page, 'Home')).toHaveAttribute('aria-current', 'page');

  await link(page, 'Runs').click();
  const runs = await section(page, 'runs');
  expect(hash(page)).toBe('#/runs?env=prod');
  await runs.getByRole('button', { name: 'prod' }).click();
  await server(page, { reset: true });
  await runs.getByRole('menuitemradio', { name: /staging/ }).click();
  await expect.poll(() => hash(page)).toBe('#/runs?env=staging');
  // Every part reads again, and only for the environment that is shown now.
  const parts = async () =>
    (await server(page)).asked.filter((one) => !one.startsWith('GET /incidents'));
  await expect.poll(parts).toEqual(['GET /runs?env=staging']);

  // The environment stays when the section changes.
  await link(page, 'Home').click();
  const home = await section(page, 'home');
  await expect(home.getByRole('button', { name: 'staging' })).toBeVisible();
  await page.goBack();
  await section(page, 'runs');
  expect(hash(page)).toBe('#/runs?env=staging');
  await page.goBack();
  await expect(runs.getByRole('button', { name: 'prod' })).toBeVisible();
  await page.goForward();
  await expect(runs.getByRole('button', { name: 'staging' })).toBeVisible();
});

test('mg_req_1442_frame_links_search_and_states: a link opens the same screen for another person', async ({
  page,
  browser,
}) => {
  await openApp(page);
  await (await section(page, 'home')).getByRole('button', { name: 'Runs' }).click();
  const run = await section(page, 'runs');
  await expect(run.getByRole('row')).toHaveCount(2);
  expect(hash(page)).toBe(`#/runs/${FAILED}?env=prod`);
  await link(page, 'Runs').click();
  await run.getByRole('switch', { name: 'Failed' }).click();
  await expect.poll(() => hash(page)).toBe('#/runs?env=prod&state=failed');
  // A filter makes no step of its own.
  await page.goBack();
  await expect.poll(() => hash(page)).toBe(`#/runs/${FAILED}?env=prod`);

  const at = '2026-12-01T12:00:00.000Z';
  const other = await (await browser.newContext()).newPage();
  await other.goto(`${new URL('/', page.url()).href}#/runs?env=staging&at=${at}&state=failed`);
  const same = await section(other, 'runs');
  await expect(same.getByRole('switch', { name: 'Failed' })).toBeChecked();
  await expect(same.getByRole('row')).toHaveCount(2);
  await expect(same.getByRole('button', { name: 'staging' })).toBeVisible();
  await same.getByRole('button', { name: /Back to now/ }).click();
  await expect.poll(() => hash(other)).toBe('#/runs?env=staging&state=failed');
  await other.goto(`${new URL('/', page.url()).href}#ornis:mergus/run/${FAILED}`);
  await other.reload();
  await expect.poll(() => hash(other)).toBe(`#/runs/${FAILED}?env=prod`);
  await other.context().close();
});

test('mg_req_1442_frame_links_search_and_states: a panel beside a section has its address', async ({
  page,
}) => {
  await openApp(page, '#/data');
  const data = await section(page, 'data');
  await data.getByRole('button', { name: 'sales_by_day' }).click();
  await expect(page.getByRole('dialog', { name: 'Orders' })).toBeVisible();
  const panel = page.frameLocator('mg-dialog iframe');
  await expect(panel.getByText(/^sales_by_day: \d+/)).toBeVisible();
  expect(hash(page)).toContain('panel=ornis%3Amergus%2Fgold%2Fsales_by_day');
  await page.reload();
  await expect(panel.getByText(/^sales_by_day: \d+/)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect.poll(() => hash(page)).toBe('#/data?env=prod');
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('mg_req_1442_frame_links_search_and_states: an address of nothing says so', async ({
  page,
}) => {
  for (const wrong of ['#/unknown', '#/runs/1/2', '#ornis:mergus/unknown/1', '#nothing']) {
    await openApp(page, wrong);
    await expect(page.getByText('This address shows nothing')).toBeVisible();
    await page.goto('about:blank');
  }
  await openApp(page, '#/unknown');
  await page.getByRole('button', { name: 'Go to Home' }).click();
  await section(page, 'home');
});

test('mg_req_1442_frame_links_search_and_states: the search finds, forgives and never runs', async ({
  page,
}) => {
  await openApp(page);
  const home = await section(page, 'home');
  // The keys work inside the frame of a piece too.
  await home.getByRole('button', { name: 'Runs' }).focus();
  await page.keyboard.press('Control+k');
  const field = page.getByRole('combobox', { name: 'Search' });
  await expect(field).toBeFocused();
  await field.fill('oders_clean_8000');
  await expect(options(page).getByRole('option')).toHaveCount(1);
  await expect(options(page).getByRole('option')).toContainText('orders_clean_8000');
  await page.keyboard.press('Enter');
  await section(page, 'flow');
  expect(hash(page)).toBe('#/flow/model/orders_clean_8000?env=prod');

  await page.keyboard.press('Control+k');
  // The focus comes from the frame of the piece, which is another process.
  await expect(field).toBeFocused();
  await field.fill('shop');
  await expect(options(page).getByRole('option').first()).toContainText('Source');
  await field.fill('nothing like it');
  await expect(page.getByText('Nothing has that name')).toBeVisible();
  await field.fill('setings');
  await expect(options(page).getByRole('option', { name: 'Settings' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(field).toBeHidden();

  // An action opens its question; only the answer runs it.
  await page.getByRole('button', { name: 'Search' }).click();
  await expect(field).toBeFocused();
  await field.fill('run now');
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: 'Run every table now?' });
  await expect(dialog).toBeVisible();
  const ran = async () =>
    (await server(page)).asked.filter((one) => one.startsWith('POST /actions'));
  expect(await ran()).toEqual([]);
  await question(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(dialog).toBeHidden();
  expect(await ran()).toEqual([]);
  expect(hash(page)).toBe('#/runs?env=prod');
  await (await section(page, 'runs')).getByRole('button', { name: 'Run now' }).click();
  await question(page).getByRole('button', { name: 'Run now' }).click();
  await expect(page.getByText('Running', { exact: true })).toBeVisible();
  expect(await ran()).toHaveLength(1);
});

test('mg_req_1442_frame_links_search_and_states: the search answers within 100 ms', async ({
  page,
}) => {
  await openApp(page);
  await section(page, 'home');
  await page.keyboard.press('Control+k');
  const times = await page.evaluate(async () => {
    const search = document.querySelector('mg-app')?.shadowRoot?.querySelector('mg-search');
    const root = search?.shadowRoot;
    const input = root?.querySelector('input');
    const list = root?.querySelector('ul');
    if (input == null || list == null) throw new Error('there is no search');
    const found: number[] = [];
    for (const words of ['orders', 'custmers', 'invoices_joined', 'returns_weekly_99', 'bank']) {
      const from = performance.now();
      const shown = new Promise<void>((done) => {
        const start = words.slice(0, 3);
        const look = (): void => {
          if (list.textContent.includes(start)) done();
          else requestAnimationFrame(look);
        };
        look();
      });
      input.value = words;
      input.dispatchEvent(new Event('input'));
      await shown;
      found.push(performance.now() - from);
    }
    return found;
  });
  expect(Math.max(...times)).toBeLessThan(100);
  const entries = await page.request.get('/api/v1/search?text=orders');
  const body = (await entries.json()) as unknown[];
  expect(body).toHaveLength(20);
  expect(body.every(isEntry)).toBe(true);
});

test('mg_req_1442_frame_links_search_and_states: loading, empty, error and stale', async ({
  page,
}) => {
  // Loading: the shape of what comes, which is drawn after 200 ms and not before.
  await openApp(page, '#/runs', {}, { slow: 900 });
  const runs = await section(page, 'runs');
  await expect(runs.locator('mg-skeleton div:not(.early)')).toBeVisible();
  const early = await runs.evaluate(async () => {
    const shape = document.createElement('mg-skeleton') as HTMLElement & {
      updateComplete: Promise<unknown>;
    };
    document.body.append(shape);
    const from = performance.now();
    await shape.updateComplete;
    while (shape.shadowRoot?.querySelector('.early') !== null) {
      await new Promise(requestAnimationFrame);
    }
    shape.remove();
    return performance.now() - from;
  });
  expect(early).toBeGreaterThan(190);
  expect(early).toBeLessThan(400);
  await expect(runs.getByRole('row')).toHaveCount(4);

  // Error: what happened, what to do and where, and a way to try again.
  await server(page, { slow: 0, fails: '/runs' });
  await page.reload();
  const failed = await section(page, 'runs');
  await expect(failed.getByRole('alert')).toContainText('The runs could not be read');
  await expect(failed.getByText('Close the program that has them open.')).toBeVisible();
  await expect(
    failed.getByText('MG-1402 \u00b7 mergus/operations/operations.sqlite'),
  ).toBeVisible();
  await server(page, { fails: '' });
  await failed.getByRole('button', { name: 'Try again' }).click();
  await expect(failed.getByRole('row')).toHaveCount(4);
  // A value that is not known says why.
  await expect(failed.locator('mg-unknown').last()).toHaveText('Not known: Running');

  // Stale: what was there stays, with since when, until the server answers again.
  await server(page, { silent: true });
  await expect(page.getByText('Mergus does not answer')).toBeVisible();
  await failed.evaluate(() => {
    const screen = document.querySelector('sample-runs') as unknown as {
      runs: { load(): Promise<void> };
    };
    void screen.runs.load();
  });
  await expect(failed.getByText(/^No connection since \d/)).toBeVisible();
  await expect(failed.getByRole('row')).toHaveCount(4);
  await server(page, { silent: false });
  await expect(failed.getByText(/^No connection since/)).toHaveCount(0);
  await expect(page.getByText('Mergus does not answer')).toHaveCount(0);

  // Empty: what it is for and the first step.
  await server(page, { empty: '/runs' });
  await page.reload();
  const empty = await section(page, 'runs');
  await expect(empty.getByText('Your runs show up here.')).toBeVisible();
  await expect(empty.getByRole('button', { name: 'Run now' })).toHaveCount(1);
});

test('mg_req_1442_frame_links_search_and_states: times are of the project', async ({ page }) => {
  await openApp(page, '#/runs');
  const runs = await section(page, 'runs');
  const time = runs.locator('mg-time').nth(1);
  await expect(time).toContainText('2 hours ago');
  const value = await time.locator('time').getAttribute('datetime');
  const lima = new Intl.DateTimeFormat('en-US', {
    hour: 'numeric',
    minute: '2-digit',
    timeZone: 'America/Lima',
  }).format(new Date(value ?? ''));
  await expect(time).toContainText(lima);
  await time.getByRole('button').click();
  await expect(time).toContainText(`${(value ?? '').slice(0, 16).replace('T', ' ')} UTC`);
});

test('mg_req_1442_frame_links_search_and_states: one environment is not a choice', async ({
  page,
}) => {
  await openApp(page, '', {}, { many: false });
  const home = await section(page, 'home');
  await expect(home.getByText('The orders of today did not load')).toBeVisible();
  await expect(home.getByRole('button', { name: 'prod' })).toHaveCount(0);
  expect(hash(page)).toBe('#/home');
});

test('mg_req_1421_the_bar_of_a_phone', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page);
  await section(page, 'home');
  const bar = page.getByRole('navigation');
  await expect(bar.getByRole('link')).toHaveText(['Home', 'Flow', 'Runs', /^\s*Incidents/]);
  await link(page, 'Flow').click();
  await section(page, 'flow');
  await bar.getByRole('button', { name: 'More' }).click();
  await expect(bar.getByRole('link')).toHaveText([
    ...['Home', 'Flow', 'Runs', /^\s*Incidents/],
    ...['Stored data', 'Connections', 'Models', 'Settings'],
  ]);
  await link(page, 'Settings').click();
  await section(page, 'settings');
  await expect(link(page, 'Settings')).toBeHidden();
  // The bar marks where the person came from.
  await expect(link(page, 'Flow')).toHaveAttribute('aria-current', 'true');
});

test('mg_req_1421_the_navigation_of_a_computer', async ({ page }) => {
  await openApp(page);
  await section(page, 'home');
  await expect(page.getByRole('navigation').getByRole('link')).toHaveText([
    ...['Home', 'Flow', 'Stored data', 'Runs', /^\s*Incidents/],
    ...['Connections', 'Models', 'Settings'],
  ]);
  // A build without sections has no manifest, and says it.
  await page.route('**/ceyx.ui_manifest.json', (route) => route.fulfill({ status: 404 }));
  await page.reload();
  await expect(page.getByText('No section works yet')).toBeVisible();
  await expect(page.getByRole('link')).toHaveCount(0);
});

test('mg_req_1427_the_logo_moves_only_in_a_long_opening', async ({ page }) => {
  await openApp(page, '', { theme: 'dark' }, { slow: 1500 });
  const logo = page.locator('mg-app img');
  await expect(page.locator('mg-app main[aria-busy]')).toBeAttached();
  expect(await logo.count()).toBe(0);
  await expect(logo).toHaveAttribute('src', /mergus-moving-dark/);
  await expect(page.getByRole('status')).toHaveText('Opening your project\u2026');
  expect(await logo.evaluate((one: HTMLImageElement) => one.naturalWidth)).toBeGreaterThan(0);
  await section(page, 'home');
  await expect(logo).toHaveCount(0);
  // A server that does not answer is said, and the page opens when it does.
  await server(page, { silent: true, slow: 0 });
  await page.route('**/*', (route) =>
    route.request().url().includes('/api/') ? route.abort() : route.continue(),
  );
  await server(page, { silent: false });
  await page.reload();
  await expect(page.getByRole('alert')).toContainText('Mergus does not answer');
  await page.unrouteAll();
  await section(page, 'home');
});

test('mg_req_1439_the_person_picks_the_look_in_the_frame', async ({ page }) => {
  await openApp(page, '#/settings');
  const settings = await section(page, 'settings');
  await settings.getByLabel('Name of the table').fill('orders');
  await page.getByRole('button', { name: 'Look' }).click();
  await page.getByLabel('Theme').selectOption('dark');
  // The piece follows without being mounted again.
  await expect(settings.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(settings.getByLabel('Name of the table')).toHaveValue('orders');
  await page.getByLabel('Density').selectOption('compact');
  await expect(settings.locator('html')).toHaveAttribute('data-density', 'compact');

  // Another language starts the piece again: what is not saved is asked first.
  await page.getByLabel('Language').selectOption('es');
  await page.getByRole('button', { name: 'Stay' }).click();
  await expect(page.getByLabel('Language')).toHaveValue('en');
  await page.getByLabel('Language').selectOption('es');
  await page.getByRole('button', { name: 'Leave without saving' }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'es');
  const again = await section(page, 'settings');
  await expect(again.getByRole('heading', { name: 'Ajustes' })).toBeVisible();
});

test('mg_req_1421_a_table_on_a_phone_cuts_nothing', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page, '#/runs');
  const runs = await section(page, 'runs');
  await expect(runs.getByRole('row')).toHaveCount(4);
  const rows = runs.locator('.rows [role="row"]');
  await expect
    .poll(() =>
      rows.evaluateAll((all) => {
        const areas = all.map((row) => row.getBoundingClientRect());
        const cut = all.flatMap((row) =>
          [...row.children].filter(
            (cell) => cell.scrollHeight > cell.clientHeight || cell.scrollWidth > cell.clientWidth,
          ),
        );
        const over = areas.filter((area, at) => area.top < (areas[at - 1]?.bottom ?? 0) - 0.5);
        return [cut.length, over.length];
      }),
    )
    .toEqual([0, 0]);
  await expect(rows.first()).toContainText('now');
});

test('mg_req_1442_only_another_module_says_its_name_in_a_question', async ({ page }) => {
  await page.route('**/ceyx.ui_manifest.json', async (route) => {
    const manifest = (await (await route.fetch()).json()) as object;
    await route.fulfill({ json: { ...manifest, module: 'other' } });
  });
  await openApp(page, '#/runs');
  await (await section(page, 'runs')).getByRole('button', { name: 'Run now' }).click();
  await expect(
    question(page).getByText('This question is from Runs, a part of other.'),
  ).toBeAttached();
});

test('mg_req_1431_a_token_waits_in_memory_for_an_answer', async ({ page }) => {
  let lost = 0;
  await page.route('**/api/v1/session', async (route) => {
    lost += 1;
    await (lost === 1 ? route.abort() : route.continue());
  });
  await openApp(page, '#example-token-of-the-first-address', {}, { session: true });
  await expect(page.getByRole('alert')).toContainText('Mergus does not answer');
  expect(page.url()).not.toContain('token');
  await section(page, 'home');
  expect(lost).toBe(2);
  // It was answered: the frame has it no more, and what comes later opens nothing.
  const { asked } = await server(page);
  expect(asked.filter((one) => one.startsWith('POST /session'))).toHaveLength(1);
});

test('mg_req_1442_the_search_opens_only_what_matches_the_words', async ({ page }) => {
  await openApp(page);
  await section(page, 'home');
  await page.keyboard.press('Control+k');
  const field = page.getByRole('combobox', { name: 'Search' });
  await expect(field).toBeFocused();
  await field.fill('orders_clean_8000');
  await expect(options(page).getByRole('option')).toContainText(['orders_clean_8000']);

  // The project has not answered the new words: what came for the old ones is not theirs.
  await server(page, { slow: 3000 });
  await field.fill('customers');
  await expect(options(page).getByText('orders_clean_8000')).toHaveCount(0);
  await page.keyboard.press('Enter');
  await expect(field).toBeVisible();
  expect(hash(page)).not.toContain('orders_clean_8000');
  // What matches them stays while the answer comes.
  await field.fill('orders_clean_80');
  await expect(options(page).getByText('orders_clean_8000')).toBeVisible({ timeout: 2000 });
});

/** Notes in `window.seen` each new text and place of what `find` gives, as it was painted. */
const watch = (find: string): string => `
  window.seen = [];
  const note = () => {
    const at = (${find})();
    if (at === undefined) return;
    const last = JSON.stringify(at);
    if (window.seen.at(-1) !== last) window.seen.push(last);
  };
  const next = () => requestAnimationFrame(() => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = note;
    port2.postMessage(null);
    next();
  });
  next();
`;
const seen = async (at: { evaluate: Page['evaluate'] }): Promise<unknown[]> =>
  (await at.evaluate(() => (window as unknown as { seen: string[] }).seen)).map(
    (one) => JSON.parse(one) as unknown,
  );

for (const [width, height] of [
  [390, 844],
  [1280, 800],
] as const) {
  test(`mg_req_1442_the_search_stays_still ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await openApp(page);
    await section(page, 'home');
    await page.keyboard.press('Control+k');
    const field = page.getByRole('combobox', { name: 'Search' });
    await expect(field).toBeFocused();
    // Past the motion with which it enters, whatever it finds its top stays.
    const top = async () => (await field.boundingBox())?.y;
    await expect.poll(top).toBe(60);
    await field.fill('orders');
    await expect(options(page).getByRole('option')).toHaveCount(20);
    expect(await top()).toBe(60);
    await field.fill('nothing like it');
    await expect(page.getByText('Nothing has that name')).toBeVisible();
    expect(await top()).toBe(60);

    // It leaves with what it had, in the shape it had.
    await field.fill('orders');
    await expect(options(page).getByRole('option')).toHaveCount(20);
    await page.evaluate(
      watch(`() => {
        const root = document.querySelector('mg-app').shadowRoot;
        const over = root.querySelector('mg-search').shadowRoot.querySelector('dialog');
        const { width, height } = over.getBoundingClientRect();
        if (width === 0) return undefined;
        return [width, height, over.querySelector('ul').clientWidth, over.innerText];
      }`),
    );
    await page.waitForTimeout(100);
    await page.keyboard.press('Escape');
    await expect(field).toBeHidden();
    expect(await seen(page)).toHaveLength(1);
  });

  test(`mg_req_1442_a_part_arrives_without_a_jump ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    // The height with which the part is painted in each frame. The observer gets it once the
    // layout of the frame has ended; any other task may read one that nobody sees.
    await page.addInitScript(() => {
      const seen: string[] = [];
      Object.assign(window, { seen });
      const next = (): void => {
        const root = document.querySelector('sample-runs')?.shadowRoot;
        const part = root?.querySelector('mg-panel')?.shadowRoot?.querySelector('section');
        if (part != null && getComputedStyle(part).visibility !== 'hidden') {
          const observer = new IntersectionObserver(([entry]) => {
            observer.disconnect();
            const height = String(Math.round(entry?.boundingClientRect.height ?? 0));
            if (seen.at(-1) !== height) seen.push(height);
          });
          observer.observe(part);
        }
        requestAnimationFrame(next);
      };
      requestAnimationFrame(next);
    });
    await openApp(page, '#/runs');
    const runs = await section(page, 'runs');
    await expect(runs.getByRole('row')).toHaveCount(4);
    await page.waitForTimeout(300);
    expect(await seen(runs)).toHaveLength(1);
  });
}

for (const width of [390, 1280]) {
  test(`mg_req_1421_the_open_incidents_are_counted ${width}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await openApp(page, '', {}, { incidents: 0 });
    await section(page, 'home');
    const incidents = page.getByRole('navigation').getByRole('link', { name: /^Incidents/ });
    const number = page.locator('mg-navigation b');
    await expect
      .poll(async () => (await server(page)).asked)
      .toContain('GET /incidents?state=open&env=prod&limit=1000');
    // Nothing when none is open.
    await expect(incidents).toHaveAccessibleName('Incidents');
    await expect(number).toHaveCount(0);
    // Another one opens, whoever ran it: the number changes by itself.
    await server(page, { incidents: 2, event: 'incident' });
    await expect(incidents).toHaveAccessibleName('Incidents 2 open');
    await expect(number).toHaveText(['2']);
    await expect(number).toBeVisible();
    // More than one page of them is counted whole.
    await server(page, { incidents: 1200, event: 'incident' });
    await expect(number).toHaveText(['1200']);
    await server(page, { incidents: 2, event: 'incident' });
    await expect(number).toHaveText(['2']);
    // A number that is not known is not shown, and comes back when it is.
    await server(page, { fails: '/incidents', event: 'incident' });
    await expect(number).toHaveCount(0);
    await server(page, { fails: '', event: 'published' });
    await expect(number).toHaveText(['2']);
    // It is the one of the environment that is seen.
    await page.goto('/#/home?env=staging');
    await expect
      .poll(async () => (await server(page)).asked)
      .toContain('GET /incidents?state=open&env=staging&limit=1000');
  });
}

test('mg_req_1431_a_new_address_opens_the_session_in_the_same_tab', async ({ page }) => {
  await openApp(page, '#/runs', {}, { session: true });
  await expect(page.getByText('This page needs a new address')).toBeVisible();
  // The browser does not load the page again when only what follows `#` changes.
  await page.evaluate(() => {
    Object.assign(window, { same: true });
  });
  const address = '/#example-token-of-the-first-address';
  await page.goto(address);
  await section(page, 'home');
  expect(await page.evaluate(() => 'same' in window)).toBe(true);
  expect(page.url()).not.toContain('token');
  await expect(page.locator('mg-navigation b')).toHaveText(['1']);

  // The session ends while it is used, as when the server starts again: the same screen and
  // its events come back with the next address.
  await link(page, 'Runs').click();
  await section(page, 'runs');
  const screen = hash(page);
  await page.context().clearCookies();
  await server(page, { end: true });
  await expect(page.getByText('This page needs a new address')).toBeVisible();
  await server(page, { used: false });
  await page.goto(address);
  await section(page, 'runs');
  expect(hash(page)).toBe(screen);
  await expect.poll(async () => (await server(page)).streams).toBe(1);
  await server(page, { incidents: 3, event: 'incident' });
  await expect(page.locator('mg-navigation b')).toHaveText(['3']);

  // An address that was used changes nothing for who already has a session.
  await page.goto(address);
  await expect.poll(() => hash(page)).toBe(screen);
  await expect((await section(page, 'runs')).getByRole('row')).toHaveCount(4);
});

test('mg_req_1427_a_phone_says_mergus_before_the_project', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page);
  await section(page, 'home');
  const mark = page.getByRole('img', { name: 'Mergus', exact: true });
  await expect(mark).toHaveCount(1);
  const at = await mark.boundingBox();
  const name = await page.getByText('Corner shop').boundingBox();
  if (at === null || name === null) throw new Error('it is not drawn');
  expect([at.width, at.height]).toEqual([20, 20]);
  expect(at.x + at.width).toBeLessThan(name.x);
  // Both are on one line.
  expect(at.y + at.height / 2).toBeCloseTo(name.y + name.height / 2, 0);
  // On a computer the bar has the logo with its word, and only that one.
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(page.locator('mg-logo')).toHaveCount(1);
  await expect(page.locator('mg-logo[named]')).toBeVisible();
});

for (const motion of ['no-preference', 'reduce'] as const) {
  test(`mg_req_1427_the_logo_repeats_while_it_opens ${motion}`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: motion });
    await openApp(page, '', {}, { slow: 9000 });
    const logo = page.locator('mg-app img');
    await expect(logo).toBeVisible();
    const still = motion === 'reduce';
    await expect
      .poll(() => logo.evaluate((one: HTMLImageElement) => one.currentSrc))
      .toMatch(still ? /mergus-mark-/ : /mergus-moving-/);
    // It takes 3.4 seconds to form. After them it forms again, or it is still.
    await page.waitForTimeout(3600);
    const images = new Set<string>();
    for (let turn = 0; turn < 4; turn += 1) {
      images.add((await logo.screenshot()).toString('base64'));
      await page.waitForTimeout(200);
    }
    if (still) expect(images.size).toBe(1);
    else expect(images.size).toBeGreaterThan(1);
  });
}

test('mg_req_1441_a_late_route_of_a_piece_keeps_the_address_of_the_person', async ({ page }) => {
  await openApp(page);
  await section(page, 'home');
  // The piece that is left tells its route when the person already went to another address.
  const after = await page.evaluate(async () => {
    const app = document.querySelector('mg-app');
    const home = app?.shadowRoot?.querySelector('mg-piece');
    if (home == null) throw new Error('home is not on the page');
    const gone = new Promise((go) => {
      window.addEventListener('popstate', go, { once: true });
    });
    location.hash = '#/runs';
    await gone;
    home.dispatchEvent(new CustomEvent('piece-route', { detail: '/?env=prod&kind=late' }));
    return location.hash;
  });
  expect(after).toBe('#/runs');
  await section(page, 'runs');
  expect(hash(page)).toMatch(/^#\/runs/);
});
