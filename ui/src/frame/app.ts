import { actions } from 'virtual:mergus-actions';
import { css, html, nothing, type TemplateResult } from 'lit';
import { customElement, property, query, state } from 'lit/decorators.js';
import { live } from 'lit/directives/live.js';
import { repeat } from 'lit/directives/repeat.js';
import markDark from '../../../spec/ui/logo/mergus-mark-dark.svg?url&no-inline';
import mark from '../../../spec/ui/logo/mergus-mark.svg?url&no-inline';
import movingDark from '../../../spec/ui/logo/mergus-moving-dark.svg?url&no-inline';
import moving from '../../../spec/ui/logo/mergus-moving.svg?url&no-inline';
import { base, MgElement } from '../components/base';
import { type IconName, ICONS } from '../components/icons';
import type { Key, Level, Question } from '../messages/messages';
import { formatRoute, parseRoute, type Route } from '../messages/route';
import { language, text } from '../text/messages';
import { choose, languageOf, lookOf, type Preferences } from '../tokens/preferences';
import {
  type Address,
  exists,
  follow,
  formatAddress,
  parseAddress,
  sections,
  tokenOf,
} from './address';
import { Incidents } from './incidents';
import { inLanguage, type Piece } from './manifest';
import { Narrow } from '../components/narrow';
import type { Place } from './navigation';
import type { Asked, PieceFrame } from './piece';
import type { Found } from './search';
import { Session } from './session';
import '../components/button';
import '../components/dialog';
import '../components/empty';
import '../components/icon';
import '../components/notice';
import '../components/toast';
import './logo';
import './look';
import './navigation';
import './piece';
import './search';

/** The order of the navigation (MG-REQ-1421). A section that is not here has no place in it. */
const ORDER = [
  'home',
  'flow',
  'data',
  'runs',
  'incidents',
  'changes',
  'connections',
  'models',
  'settings',
];
/** The module whose questions need no name. */
const OWN = 'mergus';
/** What the bar of a phone holds, besides "More" (MG-REQ-1421.3). */
const BAR = ['home', 'flow', 'runs', 'incidents'];
/** The sections that stay loaded, so that going back to one shows it at once. */
const KEPT = 3;
/** An opening that takes less shows nothing (MG-REQ-1427.5). */
const OPENING = 500;

const ICON: Readonly<Record<Level, IconName>> = {
  info: 'info',
  success: 'circle-check',
  warning: 'triangle-alert',
  error: 'circle-x',
};

const command = (event: Pick<Key, 'key' | 'alt' | 'shift'>, control: boolean): boolean =>
  control && !event.alt && !event.shift && event.key.toLowerCase() === 'k';

interface Asking {
  /** Whose question it is, when it is not of Mergus. */
  readonly from?: string;
  readonly question: Question;
  /** The button that does nothing. */
  readonly no: string;
  readonly answer: (yes: boolean) => void;
}

/**
 * The frame of the mini-host (MG-REQ-1442): the sections, the search, the address and what the
 * pieces ask of the page around them. What each section shows is its piece's.
 */
@customElement('mg-app')
export class App extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        display: grid;
        grid-template: minmax(0, 1fr) / auto minmax(0, 1fr);
        block-size: 100dvh;
        background: var(--color-surface-sunken);
      }
      main {
        display: flex;
        flex-direction: column;
        min-block-size: 0;
        min-inline-size: 0;
      }
      main > mg-piece {
        flex: 1;
        min-block-size: 0;
      }
      main > mg-notice {
        margin: var(--space-8) var(--space-16) 0;
      }
      .center {
        display: grid;
        grid-column: 1 / -1;
        justify-items: center;
        align-content: center;
        gap: var(--space-24);
        block-size: 100dvh;
        padding: var(--space-16);
      }
      .center img {
        display: block;
        block-size: calc(var(--signin-logo-height) * 2);
      }
      .center p {
        margin: 0;
        color: var(--color-text-dimmed);
      }
      .project {
        margin: 0 var(--space-12) var(--space-8);
        overflow: hidden;
        color: var(--mg-bar-strong);
        font-weight: 500;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .on-bar {
        display: flex;
        align-items: center;
        gap: var(--space-12);
        inline-size: 100%;
        min-block-size: max(var(--mg-row), var(--mg-control));
        padding: 0 var(--space-12);
        border: 0;
        border-radius: var(--radius-control);
        background: transparent;
        color: var(--mg-bar-text);
        font-weight: 500;
        text-align: start;
        cursor: pointer;
      }
      .on-bar:hover {
        color: var(--mg-bar-strong);
      }
      .on-bar:active {
        transform: scale(0.98);
      }
      .on-bar:focus-visible {
        outline-color: var(--mg-bar-text);
      }
      .search {
        margin-block-end: var(--space-8);
        border: var(--stroke-1) solid var(--mg-bar-selected-surface);
      }
      kbd {
        margin-inline-start: auto;
        font: var(--font-size-label);
      }
      header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding-inline: var(--space-8);
        background: var(--mg-bar-surface);
      }
      /* As high as the text beside it. */
      header mg-logo {
        flex: none;
        block-size: calc(var(--space-16) + var(--space-4));
        margin-inline-start: var(--space-8);
      }
      header .project {
        flex: 1;
        min-inline-size: 0;
        margin-block: 0;
      }
      header .on-bar {
        justify-content: center;
        inline-size: var(--mg-control);
        padding: 0;
      }
      .toast {
        display: flex;
        align-items: center;
        gap: var(--space-8);
      }
      @media (width < 640px) {
        :host {
          grid-template: auto minmax(0, 1fr) auto / minmax(0, 1fr);
        }
        mg-navigation {
          order: 1;
        }
      }
    `,
  ];

  @property({ attribute: false }) preferences!: Preferences;
  @state() private address: Address | undefined;
  /** The sections that are loaded, in the order they came. */
  @state() private loaded: readonly { readonly id: string; readonly route: string }[] = [];
  @state() private slow = false;
  @state() private searching = false;
  @state() private looking = false;
  @state() private asking: readonly Asking[] = [];
  @state() private told: { readonly level: Level; readonly text: string } | undefined;
  @query('mg-piece:not([hidden])') private readonly shown!: PieceFrame | null;
  readonly #session = new Session(() => {
    this.#ready();
  });
  readonly #incidents = new Incidents(this.#session, () => {
    this.requestUpdate();
  });
  readonly #narrow = new Narrow(this);
  /** The titles that the pieces gave, by section. */
  readonly #titles = new Map<string, string>();
  /** The sections, the last shown at the end: the first of them leaves first. */
  #recent: string[] = [];
  /** The last section of the bar of a phone that was shown. */
  #from = '';
  /** The place in the history of the browser of what is shown. */
  #index = 0;
  /** How many addresses of the browser wait for the section that is left. */
  #arriving = 0;
  /** Whether the next change of address only undoes one. */
  #undoes = false;
  #lost = false;

  override connectedCallback(): void {
    super.connectedCallback();
    window.addEventListener('popstate', this.#arrived);
    window.addEventListener('keydown', this.#key);
    setTimeout(() => {
      this.slow = true;
    }, OPENING);
    void this.#session.open();
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#incidents.stop();
    this.#session.events.stop();
    window.removeEventListener('popstate', this.#arrived);
    window.removeEventListener('keydown', this.#key);
  }

  readonly #key = (event: KeyboardEvent): void => {
    if (this.#session.state !== 'ready') return;
    const { key, altKey: alt, shiftKey: shift } = event;
    if (!command({ key, alt, shift }, event.ctrlKey || event.metaKey)) return;
    event.preventDefault();
    this.searching = true;
  };

  /** The session changed: the first time that it is ready, the address says what to show. */
  #ready(): void {
    const { state: now, since } = this.#session;
    if (now === 'ready' && this.address === undefined) void this.#show(this.#here(), false);
    // The piece that is seen reads again what it could not read.
    if (this.#lost && since === undefined) this.shown?.seen();
    this.#lost = since !== undefined;
    this.requestUpdate();
  }

  /** What the address of the page says; without one, the first section. */
  #here(): Address | undefined {
    const { manifest } = this.#session;
    if (manifest === undefined) return undefined;
    const hash = decodeHash(location.hash);
    if (hash.startsWith('#ornis:')) return this.#of(hash.slice(1));
    if (hash === '' || hash === '#' || hash === '#/') {
      const [first] = this.#places();
      return first === undefined ? undefined : this.#start(first.id);
    }
    return parseAddress(location.hash);
  }

  /** The first screen of a section, with the environment and the time of the one that is shown. */
  #start(piece: string, path = '/'): Address {
    const { environment = '', at = '' } = this.address?.route ?? {};
    return { piece, route: { path, environment, at, filters: {} }, panel: '' };
  }

  /** Where a reference is seen: its section, or a panel beside the section that is shown. */
  #of(reference: string): Address | undefined {
    const { manifest } = this.#session;
    const to = manifest === undefined ? undefined : follow(manifest, reference);
    if (to === undefined) return undefined;
    if (to.piece.kind === 'section') return this.#start(to.piece.id, to.path);
    const [first] = this.#places();
    const now = this.address ?? (first === undefined ? undefined : this.#start(first.id));
    return now === undefined ? undefined : { ...now, panel: reference };
  }

  #places(): readonly Piece[] {
    const all = sections(this.#session.manifest);
    return ORDER.flatMap((id) => all.find((piece) => piece.id === id) ?? []);
  }

  #piece(id: string): Piece | undefined {
    return this.#session.manifest?.pieces.find((piece) => piece.id === id);
  }

  #name(id: string): string {
    return inLanguage(this.#piece(id)?.title ?? [], language());
  }

  /** The person went back, forward or to a link. */
  readonly #arrived = (event: PopStateEvent): void => {
    if (this.#undoes) {
      this.#undoes = false;
      return;
    }
    if (tokenOf(location.hash) !== undefined) {
      // A new address in the same tab: it opens the session, and the screen stays the same.
      void this.#session.open();
      this.#index += 1;
      const to = this.address === undefined ? location.pathname : formatAddress(this.address);
      history.replaceState({ index: this.#index }, '', to);
      return;
    }
    const known = (event.state as { index?: number } | null)?.index;
    const index = known ?? this.#index + 1;
    this.#arriving += 1;
    void this.#show(this.#here(), true).then((shown) => {
      this.#arriving -= 1;
      if (shown) {
        this.#index = index;
        history.replaceState({ index }, '');
      } else {
        this.#undoes = true;
        history.go(this.#index - index);
      }
    });
  };

  /** Goes to `address`, as a link to it does. */
  async #go(address: Address | undefined): Promise<void> {
    if (address === undefined) {
      this.told = { level: 'warning', text: text('frame-missing') };
      return;
    }
    if (!(await this.#show(address, true))) return;
    this.#index += 1;
    history.pushState({ index: this.#index }, '', formatAddress(address));
    await this.updateComplete;
    this.shown?.focus();
  }

  /** Shows `address`, unless the person stays to save something first. */
  async #show(address: Address | undefined, asks: boolean): Promise<boolean> {
    const from = this.address;
    const leaves =
      from !== undefined &&
      (from.piece !== address?.piece || from.route.path !== address.route.path);
    if (asks && leaves && !(await this.#leave(from.piece))) return false;
    this.address = address;
    const { manifest } = this.#session;
    if (address === undefined || manifest === undefined || !exists(manifest, address)) return true;
    const { piece, route } = address;
    if (BAR.includes(piece)) this.#from = piece;
    this.#recent = [...this.#recent.filter((one) => one !== piece), piece].slice(-KEPT);
    this.#load(piece, route);
    if (!asks) history.replaceState({ index: this.#index }, '', formatAddress(address));
    return true;
  }

  /** Loads a section, or gives its route to the one that is loaded. */
  #load(id: string, route: Route): void {
    const next = { id, route: formatRoute(route) };
    const known = this.loaded.some((one) => one.id === id);
    const all = known
      ? this.loaded.map((one) => (one.id === id ? next : one))
      : [...this.loaded, next];
    this.loaded = all.filter((one) => this.#recent.includes(one.id));
  }

  /** Whether the section may leave: nothing is lost, or the person says that it may be. */
  async #leave(id: string): Promise<boolean> {
    if ((await this.shown?.leave()) !== true) return true;
    const question = {
      text: text('frame-unsaved'),
      confirm_label: text('frame-lose'),
      destructive: true,
    };
    const lose = await new Promise<boolean>((answer) => {
      this.asking = [...this.asking, { no: text('frame-stay'), question, answer }];
    });
    if (lose) this.loaded = this.loaded.filter((one) => one.id !== id);
    return lose;
  }

  /** The piece shows another route: the address follows, and a filter makes no step to go back. */
  #moved(id: string, route: string): void {
    this.loaded = this.loaded.map((one) => (one.id === id ? { id, route } : one));
    const from = this.address;
    if (from?.piece !== id) return;
    const next = parseRoute(route);
    this.address = { ...from, route: next };
    // The browser already has the address that the person goes to: it is not this piece's.
    if (this.#arriving > 0) return;
    const { path, environment, at } = from.route;
    const step =
      path !== next.path ||
      at !== next.at ||
      (environment !== '' && environment !== next.environment);
    if (step) this.#index += 1;
    const state = { index: this.#index };
    if (step) history.pushState(state, '', formatAddress(this.address));
    else history.replaceState(state, '', formatAddress(this.address));
  }

  #answer(yes: boolean): void {
    const [first, ...rest] = this.asking;
    this.asking = rest;
    first?.answer(yes);
  }

  readonly #pick = (event: CustomEvent<Found>): void => {
    const { to } = event.detail;
    void this.#go(to.startsWith('#') ? parseAddress(to) : this.#of(to));
  };

  /** What the search finds without the project: the sections and what the person may do. */
  #own(): readonly Found[] {
    const all = this.#places().map(({ id }) => ({
      to: formatAddress(this.#start(id)),
      title: this.#name(id),
      kind: 'section',
    }));
    const { environment = '', at = '' } = this.address?.route ?? {};
    const own = actions
      .filter(({ permission }) => this.#permissions().includes(permission))
      .map(({ title, piece, route }) => ({
        to: formatAddress({ piece, route: { ...parseRoute(route), environment, at }, panel: '' }),
        title: inLanguage(title, language()),
        kind: 'action',
      }));
    return [...own, ...all];
  }

  /** The person who started the server may do all that Mergus does (MG-REQ-1440.2). */
  #permissions(): readonly string[] {
    return (this.#session.manifest?.permissions ?? []).map(({ name }) => name);
  }

  readonly #look = async (event: CustomEvent<Partial<Preferences> | false>): Promise<void> => {
    if (event.detail === false) {
      this.looking = false;
      return;
    }
    const next = { ...this.preferences, ...event.detail };
    // A piece hears its language once, when it starts: another one is another start.
    const starts = languageOf(next) !== language();
    if (starts && this.address !== undefined && !(await this.#leave(this.address.piece))) {
      // The list of languages goes back to the one in use.
      this.preferences = { ...this.preferences };
      return;
    }
    choose(next);
    this.preferences = next;
    if (starts && this.address !== undefined) this.#load(this.address.piece, this.address.route);
  };

  #begun: { readonly from: string; readonly begin: PieceFrame['begin'] } | undefined;

  /** What `start` says of the person: the same object while nothing of it changes. */
  #begin(): PieceFrame['begin'] {
    const look = lookOf(this.preferences);
    const from = JSON.stringify([look.theme, look.density, language()]);
    if (this.#begun?.from !== from) {
      const formats = navigator.languages.find((tag) => tag.split('-')[0] === language());
      const begin = {
        ...look,
        language: language(),
        formats: formats ?? language(),
        permissions: this.#permissions(),
      };
      this.#begun = { from, begin };
    }
    return this.#begun.begin;
  }

  /** A person who pressed a button of Mergus knows who asks: only another module is named. */
  #whose(id: string): Pick<Asking, 'from'> {
    const module = this.#session.manifest?.module ?? OWN;
    if (module === OWN) return {};
    return { from: text('frame-from', { piece: this.#name(id), module }) };
  }

  #mount(piece: Piece, route: string, shown: boolean): TemplateResult | typeof nothing {
    const { relay } = this.#session;
    if (relay === undefined) return nothing;
    const on = <Name extends keyof Asked>(hear: (detail: Asked[Name]) => void) => {
      return (event: CustomEvent<Asked[Name]>): void => {
        hear(event.detail);
      };
    };
    return html`<mg-piece
      .piece=${piece}
      .relay=${relay}
      .route=${route}
      .begin=${this.#begin()}
      .shown=${shown}
      ?hidden=${!shown}
      @piece-route=${on<'piece-route'>((to) => {
        this.#moved(piece.id, to);
      })}
      @piece-title=${on<'piece-title'>((title) => {
        this.#titles.set(piece.id, title);
        this.requestUpdate();
      })}
      @piece-open=${on<'piece-open'>((reference) => {
        void this.#go(this.#of(reference));
      })}
      @piece-notice=${on<'piece-notice'>((notice) => {
        this.told = notice;
      })}
      @piece-confirm=${on<'piece-confirm'>((asked) => {
        this.asking = [
          ...this.asking,
          { ...this.#whose(piece.id), no: text('frame-cancel'), ...asked },
        ];
      })}
      @piece-key=${on<'piece-key'>((key) => {
        if (command(key, key.ctrl || key.meta)) this.searching = true;
      })}
    ></mg-piece>`;
  }

  #panel(): TemplateResult | typeof nothing {
    const { manifest } = this.#session;
    const { address } = this;
    if (manifest === undefined || address === undefined || address.panel === '') return nothing;
    const to = follow(manifest, address.panel);
    if (to?.piece.kind !== 'side_panel') return nothing;
    const route = formatRoute({ ...address.route, path: to.path, filters: {} });
    return html`<mg-dialog
      side
      open
      heading=${inLanguage(to.piece.title, language())}
      @mg-change=${() => {
        void this.#go({ ...address, panel: '' });
      }}
      >${this.#mount(to.piece, route, true)}</mg-dialog
    >`;
  }

  #screen(): TemplateResult | TemplateResult[] | typeof nothing {
    const { manifest } = this.#session;
    const [first] = this.#places();
    if (manifest === undefined || first === undefined) {
      return html`<mg-empty heading=${text('frame-none')}>${text('frame-none-more')}</mg-empty>`;
    }
    if (this.address !== undefined && exists(manifest, this.address)) return nothing;
    return html`<mg-empty icon="circle-help" heading=${text('frame-missing')}
      >${text('frame-missing-more')}<mg-button
        slot="action"
        kind="primary"
        @click=${() => {
          void this.#go(this.#start(first.id));
        }}
        >${text('frame-first', { section: this.#name(first.id) })}</mg-button
      ></mg-empty
    >`;
  }

  #waits(): TemplateResult {
    const { state: now } = this.#session;
    if (now === 'opening') {
      const dark = lookOf(this.preferences).theme.endsWith('dark');
      return html`<main class="center" aria-busy="true">
        ${
          this.slow
            ? html`<picture>
                  <!-- Not every browser tells an image that the person wants less motion. -->
                  <source
                    media="(prefers-reduced-motion: reduce)"
                    srcset=${dark ? markDark : mark}
                  />
                  <img src=${dark ? movingDark : moving} alt="" />
                </picture>
                <p role="status">${text('frame-opening')}</p>`
            : nothing
        }
      </main>`;
    }
    const out = now === 'out';
    return html`<main class="center">
      <mg-logo named large></mg-logo>
      <mg-notice
        kind=${out ? 'info' : 'error'}
        heading=${text(out ? 'frame-signed-out' : 'frame-unreached')}
        >${text(out ? 'frame-signed-out-more' : 'frame-unreached-more')}</mg-notice
      >
    </main>`;
  }

  #search(small: boolean): TemplateResult {
    const mac = /mac/i.test(navigator.userAgent);
    return html`<button
      slot=${small ? nothing : 'head'}
      class="on-bar ${small ? '' : 'search'}"
      type="button"
      aria-label=${small ? text('search') : nothing}
      aria-keyshortcuts=${mac ? 'Meta+K' : 'Control+K'}
      @click=${() => {
        this.searching = true;
      }}
    >
      <mg-icon size="20" name="search"></mg-icon>${
        small
          ? nothing
          : html`${text('search')}<kbd aria-hidden="true">${mac ? '\u2318 K' : 'Ctrl K'}</kbd>`
      }
    </button>`;
  }

  /** The number beside Incidents: nothing when none is open (MG-REQ-1421.4). */
  #open(): Pick<Place, 'count' | 'counted'> {
    const count = this.#incidents.open ?? 0;
    return count === 0 ? {} : { count, counted: text('frame-open', { count }) };
  }

  #navigation(): TemplateResult {
    const places: readonly Place[] = this.#places().map(({ id, icon = '' }) => ({
      value: id,
      label: this.#name(id),
      icon: icon in ICONS ? (icon as IconName) : 'circle-help',
      href: formatAddress(this.#start(id)),
      rest: !BAR.includes(id),
      ...(id === 'incidents' ? this.#open() : {}),
    }));
    const name = html`<p slot="head" class="project">${this.#session.project?.name}</p>`;
    return html`<mg-navigation
        label=${text('frame-sections')}
        more=${text('frame-more')}
        value=${this.address?.piece ?? ''}
        from=${this.#from}
        .places=${places}
      >
        ${this.#narrow.is ? nothing : [name, this.#search(false)]}
        <button
          slot="foot"
          class="on-bar"
          type="button"
          @click=${() => {
            this.looking = true;
          }}
        >
          <mg-icon size="20" name="sun-moon"></mg-icon>${text('frame-look')}
        </button>
      </mg-navigation>
      ${this.#narrow.is ? html`<header><mg-logo bar></mg-logo>${name}${this.#search(true)}</header>` : nothing}`;
  }

  #title(): string {
    const id = this.address?.piece ?? '';
    const project = this.#session.project?.name;
    if (project === undefined) return 'Mergus';
    return text('frame-title', { piece: this.#titles.get(id) ?? this.#name(id), project });
  }

  #overs(): TemplateResult {
    const [asked] = this.asking;
    return html`<mg-search
        ?open=${this.searching}
        .own=${this.#own()}
        .ask=${(words: string, signal: AbortSignal) => this.#session.search(words, signal)}
        @mg-change=${() => {
          this.searching = false;
        }}
        @mg-pick=${this.#pick}
      ></mg-search>
      <mg-dialog ?open=${this.looking} heading=${text('frame-look')} @mg-change=${this.#look}>
        ${this.looking ? html`<mg-look .preferences=${this.preferences}></mg-look>` : nothing}
      </mg-dialog>
      <mg-dialog
        id="question"
        .open=${live(asked !== undefined)}
        heading=${asked?.question.text ?? ''}
        @mg-change=${() => {
          this.#answer(false);
        }}
      >
        ${asked?.from}
        <mg-button
          slot="actions"
          first
          @click=${() => {
            this.#answer(false);
          }}
          >${asked?.no}</mg-button
        >
        <mg-button
          slot="actions"
          kind=${asked?.question.destructive === true ? 'danger' : 'primary'}
          @click=${() => {
            this.#answer(true);
          }}
          >${asked?.question.confirm_label}</mg-button
        >
      </mg-dialog>
      <mg-toast
        ?open=${this.told !== undefined}
        @mg-change=${() => {
          this.told = undefined;
        }}
        ><span class="toast"
          >${
            this.told === undefined
              ? nothing
              : html`<mg-icon name=${ICON[this.told.level]}></mg-icon>${this.told.text}`
          }</span
        ></mg-toast
      >`;
  }

  protected override updated(): void {
    const { state: now, project, since } = this.#session;
    if (now !== 'ready' || since !== undefined || this.#piece('incidents') === undefined) return;
    const chosen = this.address?.route.environment ?? '';
    this.#incidents.follow(chosen === '' ? (project?.environments[0]?.name ?? '') : chosen);
  }

  override render() {
    document.title = this.#title();
    if (this.#session.state !== 'ready') return this.#waits();
    const seen = this.#session.manifest !== undefined && this.address !== undefined;
    return html`${this.#navigation()}
      <main>
        ${
          this.#session.since === undefined
            ? nothing
            : html`<mg-notice kind="warning" heading=${text('frame-unreached')}
                >${text('frame-unreached-more')}</mg-notice
              >`
        }
        ${this.#screen()}
        ${repeat(
          this.loaded,
          ({ id }) => id,
          ({ id, route }) => {
            const piece = this.#piece(id);
            const shown = seen && id === this.address?.piece && this.#screen() === nothing;
            return piece === undefined ? nothing : this.#mount(piece, route, shown);
          },
        )}
      </main>
      ${this.#panel()} ${this.#overs()}`;
  }
}

/** The address without the signs that a browser writes for some letters of a reference. */
function decodeHash(hash: string): string {
  try {
    return decodeURIComponent(hash);
  } catch {
    return hash;
  }
}
