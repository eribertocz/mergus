/**
 * The route of a piece (MG-REQ-1457.1): the path of an object, then the environment, the time
 * shown and the filters. The same text, after the name of the section, is the address of the page
 * (MG-REQ-1442.2).
 */

/** The most characters of a route (CON-22.7). */
export const ROUTE_LIMIT = 512;

export interface Route {
  /** It starts with `/`. */
  readonly path: string;
  /** The environment shown; empty is the one the project shows first. */
  readonly environment: string;
  /** The time shown, in UTC; empty is now. */
  readonly at: string;
  /** What else narrows the screen, by name. */
  readonly filters: Readonly<Record<string, string>>;
}

/** Reads a route. */
export function parseRoute(text: string): Route {
  const [path = '', ...rest] = text.split('?');
  const values = new URLSearchParams(rest.join('?'));
  const { env = '', at = '', ...filters } = Object.fromEntries(values);
  return { path: path.startsWith('/') ? path : `/${path}`, environment: env, at, filters };
}

/** Writes a route: one screen has one text, whatever the order its filters were set in. */
export function formatRoute({ path, environment, at, filters }: Route): string {
  const values = new URLSearchParams();
  if (environment !== '') values.set('env', environment);
  if (at !== '') values.set('at', at);
  for (const name of Object.keys(filters).toSorted()) {
    const value = filters[name] ?? '';
    if (value !== '') values.set(name, value);
  }
  return values.size === 0 ? path : `${path}?${values.toString()}`;
}

/** Whether `path` is one of `templates`, such as `/runs/{run}`. */
export function matches(template: string, path: string): boolean {
  const [asked, given] = [template.split('/'), path.split('/')];
  return (
    asked.length === given.length &&
    asked.every((part, index) =>
      /^\{\w+\}$/.test(part) ? given[index] !== '' : part === given[index],
    )
  );
}
