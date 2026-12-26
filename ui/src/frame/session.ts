/** What the page knows of the server: its session, the project and whether it answers. */
import type { Environment } from '../components/scope';
import { Backoff } from '../messages/backoff';
import type { SearchEntry } from '../messages/messages';
import { isEntry } from '../messages/messages';
import { tokenOf } from './address';
import { Events } from './events';
import type { Manifest } from './manifest';
import { Relay } from './relay';

/** What the frame uses of `GET /project`. */
export interface Project {
  readonly name: string;
  readonly environments: readonly Environment[];
}

/** A page of a list (MG-REQ-1433.1): the last one has no `cursor`. */
interface List {
  readonly items?: unknown;
  readonly cursor?: string;
}

/** `out` asks for a new address: the server does not know this browser (MG-REQ-1431.2). */
export type State = 'opening' | 'ready' | 'out' | 'unreached';

const API = 'api/v1';
/** The most entries of a search (CON-24). */
const ENTRIES = 20;

class Out extends Error {}

export class Session {
  state: State = 'opening';
  project: Project | undefined;
  manifest: Manifest | undefined;
  relay: Relay | undefined;
  /** Since when the server does not answer; `undefined` while it does. */
  since: Date | undefined;
  /** The live events, in the one stream of the page. */
  readonly events = new Events(API, (reached, status) => {
    this.#reached(reached, status);
  });
  readonly #changed: () => void;
  readonly #backoff = new Backoff();
  #answered = new Date();
  #timer: ReturnType<typeof setTimeout> | undefined;
  #asking = false;
  /** The token of the address, in memory alone and only until its exchange is answered. */
  #token: string | undefined;

  /** `changed` hears each change of what this holds. */
  constructor(changed: () => void) {
    this.#changed = changed;
  }

  /** Exchanges the token of the address, when it has one, and reads the project. */
  async open(): Promise<void> {
    clearTimeout(this.#timer);
    const token = tokenOf(location.hash);
    // The token leaves the address, and the history of the browser, before anything else.
    if (token !== undefined) {
      history.replaceState(null, '', location.pathname);
      this.#token = token;
    }
    try {
      if (this.#token !== undefined) await this.#exchange(this.#token);
      const [project, manifest] = await Promise.all([
        this.#read<Project>('project'),
        this.manifest ?? pieces(),
      ]);
      this.project = project;
      this.manifest = manifest;
      if (manifest !== undefined) {
        this.relay ??= new Relay(API, manifest.backend.paths, this.events, this.#reached);
      }
      this.state = 'ready';
      this.events.resume();
      this.#back();
    } catch (error) {
      if (error instanceof Out) this.#out();
      else {
        this.state = 'unreached';
        this.#again(() => this.open());
      }
    }
    this.#changed();
  }

  /** What the project has with a name like `text`; it fails when the server does not answer. */
  async search(text: string, signal: AbortSignal): Promise<SearchEntry[]> {
    const search = this.manifest?.search;
    if (search === undefined) return [];
    const query = new URLSearchParams({ text }).toString();
    const found = await this.#read(`${search.path.slice(1)}?${query}`, signal);
    const entries = Array.isArray(found) ? found : (found as { entries?: unknown }).entries;
    if (!Array.isArray(entries)) throw new Error('the search has no entries');
    return entries.filter(isEntry).slice(0, ENTRIES);
  }

  /** The incidents that are open in `environment`; `undefined` when it cannot be known. */
  async incidents(environment: string, signal: AbortSignal): Promise<number | undefined> {
    // The most that one answer has (MG-REQ-1433.1).
    const query = new URLSearchParams({ state: 'open', env: environment, limit: '1000' });
    let count = 0;
    for (;;) {
      const page = await this.#read<List>(`incidents?${query.toString()}`, signal);
      if (!Array.isArray(page.items)) return undefined;
      count += page.items.length;
      if (page.cursor === undefined) return count;
      query.set('cursor', page.cursor);
    }
  }

  async #exchange(token: string): Promise<void> {
    const answer = await fetch(`${API}/session`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Mergus-Request': '1' },
      body: JSON.stringify({ token }),
    });
    this.#token = undefined;
    // One that was used opens nothing, but this browser may have a session: the project says it.
    if (!answer.ok && answer.status !== 401) throw new Error('the session did not open');
  }

  async #read<T>(path: string, signal?: AbortSignal): Promise<T> {
    const answer = await fetch(`${API}/${path}`, {
      cache: 'no-store',
      ...(signal === undefined ? {} : { signal }),
    });
    if (answer.status === 401) throw new Out();
    if (!answer.ok) throw new Error(`${path} answered ${answer.status}`);
    return (await answer.json()) as T;
  }

  readonly #reached = (reached: boolean, status?: number): void => {
    if (status === 401) this.#out();
    // One request without an answer is not yet a server without one: the project says it.
    else if (!reached) void this.#ask();
    else {
      this.#answered = new Date();
      if (this.since === undefined) return;
      this.#back();
    }
    this.#changed();
  };

  async #ask(): Promise<void> {
    if (this.#asking) return;
    this.#asking = true;
    try {
      this.project = await this.#read<Project>('project');
      this.#back();
    } catch (error) {
      if (error instanceof Out) this.#out();
      else {
        this.since ??= this.#answered;
        this.#again(() => this.#ask());
      }
    } finally {
      this.#asking = false;
    }
    this.#changed();
  }

  #again(work: () => Promise<void>): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void work(), this.#backoff.next());
  }

  #back(): void {
    clearTimeout(this.#timer);
    this.#backoff.worked();
    this.#answered = new Date();
    this.since = undefined;
  }

  #out(): void {
    clearTimeout(this.#timer);
    this.state = 'out';
  }
}

/** The manifest that the build wrote. A build without a section has none. */
async function pieces(): Promise<Manifest | undefined> {
  const answer = await fetch('ceyx.ui_manifest.json');
  if (answer.status === 404) return undefined;
  if (!answer.ok) throw new Error('the manifest did not come');
  return (await answer.json()) as Manifest;
}
