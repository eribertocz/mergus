import { css, type CSSResultGroup, html, type TemplateResult } from 'lit';
import { property } from 'lit/decorators.js';
import { base, MgElement } from '../components/base';
import type { Environment, Scoped } from '../components/scope';
import { setFormats } from '../text/formats';
import type { Route } from '../messages/route';
import { read } from './api';
import type { Host } from './host';
import { Part } from './part';
import '../components/page-header';
import '../components/scope';

/** What every screen uses of `GET /project`. */
export interface Project {
  readonly name: string;
  readonly time_zone: string;
  readonly environments: readonly Environment[];
}

/**
 * The screen of a section: its title, the environment and the time it shows, and its parts. All
 * of them follow the environment and the time at once (MG-REQ-1442.1).
 */
export abstract class Section extends MgElement {
  static override styles: CSSResultGroup = [
    base,
    css`
      main {
        display: grid;
        gap: var(--space-16);
        max-inline-size: var(--breakpoint-wide);
        margin-inline: auto;
        padding: var(--space-24);
      }
      @media (width < 640px) {
        main {
          padding: var(--space-16);
        }
      }
    `,
  ];

  @property({ attribute: false }) host!: Host;
  readonly #parts: Part<unknown>[] = [];
  #project: Promise<Project> | undefined;
  #environments: readonly Environment[] = [];
  #leave: (() => void) | undefined;
  /** What the parts show. */
  #route: Route | undefined;

  override connectedCallback(): void {
    super.connectedCallback();
    this.#route = this.host.route;
    this.#leave = this.host.on('route', (route) => {
      const before = this.#route;
      this.#route = route;
      if (before?.environment !== route.environment || before.at !== route.at) {
        for (const part of this.#parts) void part.load(true);
      }
      this.routed();
      this.requestUpdate();
    });
    this.routed();
    // A screen without parts has its environment too. A part that fails says it.
    this.#known().catch(() => undefined);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#leave?.();
  }

  /** The route is another one, or the first. */
  protected routed(): void {
    // Each section does what its routes ask.
  }

  /** A part of the screen, which reads its data with `work` once the project is known. */
  protected reads<T>(work: (signal: AbortSignal) => Promise<T>): Part<T> {
    const part = new Part(this, async (signal) => {
      await this.#known();
      return work(signal);
    });
    this.#parts.push(part);
    return part;
  }

  /** Reads `path` in the environment and at the time shown. */
  protected read<T>(
    path: string,
    query: Readonly<Record<string, string>> = {},
    signal?: AbortSignal,
  ): Promise<T> {
    const { environment: env, at } = this.host.route;
    return read<T>(this.host, path, { env, at, ...query }, signal);
  }

  /** The time zone and the environments; a first failure is of the part that asked. */
  async #known(): Promise<void> {
    this.#project ??= read<Project>(this.host, '/project').catch((error: unknown) => {
      this.#project = undefined;
      throw error;
    });
    const { time_zone: zone, environments } = await this.#project;
    if (this.#environments === environments) return;
    this.#environments = environments;
    setFormats({ zone });
    const [first] = environments;
    // The address names the environment when there is more than one, for who gets the link.
    if (this.host.route.environment === '' && first !== undefined && environments.length > 1) {
      this.#route = { ...this.host.route, environment: first.name };
      this.host.go({ environment: first.name });
    }
    this.requestUpdate();
  }

  /** The screen: its title, what it looks at and, under them, `parts`. */
  protected screen(heading: string, parts: unknown): TemplateResult {
    const { environment, at } = this.host.route;
    return html`<main>
      <mg-page-header heading=${heading}
        ><mg-scope
          slot="action"
          .environments=${this.#environments}
          environment=${environment}
          at=${at}
          @mg-change=${(event: CustomEvent<Scoped>) => {
            this.host.go(event.detail);
          }}
        ></mg-scope
      ></mg-page-header>
      ${parts}
    </main>`;
  }
}
