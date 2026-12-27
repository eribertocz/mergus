import { css, html, nothing, type PropertyValues } from 'lit';
import { customElement, property, query, state } from 'lit/decorators.js';
import { keyed } from 'lit/directives/keyed.js';
import { base, MgElement } from '../components/base';
import { HOST, type Key, type Level, type Question, type Start } from '../messages/messages';
import { language, text } from '../text/messages';
import { Channel } from './channel';
import { inLanguage, type Piece } from './manifest';
import type { Relay } from './relay';
import { place } from '../components/place';
import '../components/button';
import '../components/notice';
import '../components/skeleton';

/** How long a piece has to draw after its page loads (MG-REQ-1441.5). */
const READY = 5000;

/** What a piece asks of the frame, as the events of `mg-piece`. */
export interface Asked {
  'piece-route': string;
  'piece-title': string;
  'piece-open': string;
  'piece-notice': { readonly level: Level; readonly text: string };
  'piece-confirm': { readonly question: Question; readonly answer: (yes: boolean) => void };
  'piece-key': Key;
}

/**
 * One piece in its sandboxed frame (MG-REQ-1456, MG-REQ-1441). It loads when it is added to the
 * page. One that fails says so here, and leaves the rest of the page working.
 */
@customElement('mg-piece')
export class PieceFrame extends MgElement {
  static override styles = [
    base,
    css`
      :host {
        position: relative;
        block-size: 100%;
        min-block-size: var(--size-class-large-height);
      }
      iframe {
        display: block;
        inline-size: 100%;
        block-size: 100%;
        border: 0;
        opacity: 0;
      }
      iframe.ready {
        opacity: 1;
      }
      .place {
        position: absolute;
        inset: 0;
        padding: var(--space-24);
      }
    `,
  ];

  @property({ attribute: false }) piece!: Piece;
  @property({ attribute: false }) relay!: Relay;
  /** Where the files of the pieces are. */
  @property() mount = 'pieces/mergus/';
  @property() route = '/';
  @property({ type: Boolean }) shown = true;
  /** What `start` says that is of the person and of the project, not of this piece. */
  @property({ attribute: false }) begin!: Omit<Start, 'route' | 'host'>;
  @state() private ready = false;
  @state() private failed = false;
  /** Each frame that is made has its number: another number is another frame. */
  @state() private turn = 0;
  /** The height that a panel asks for. */
  @state() private height = 0;
  @query('iframe') private readonly frame!: HTMLIFrameElement | null;
  #channel: Channel | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** The route that the piece has. */
  #known = '';

  override connectedCallback(): void {
    super.connectedCallback();
    this.#wait();
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#end();
  }

  /** Whether the piece has something that is not saved. */
  async leave(): Promise<boolean> {
    return this.ready && this.#channel !== undefined ? this.#channel.leave() : false;
  }

  override focus(): void {
    // One that was just added has no frame yet.
    void this.updateComplete.then(() => {
      this.frame?.focus();
    });
  }

  /** Loads the piece again, from its first message. */
  readonly again = (): void => {
    this.#end();
    this.ready = false;
    this.failed = false;
    this.turn += 1;
    this.#wait();
  };

  #wait(): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(this.#fail, READY);
  }

  #end(): void {
    clearTimeout(this.#timer);
    this.#channel?.close();
    this.#channel = undefined;
  }

  readonly #fail = (): void => {
    this.#end();
    this.failed = true;
  };

  #say<Name extends keyof Asked>(name: Name, detail: Asked[Name]): void {
    this.dispatchEvent(new CustomEvent(name, { detail }));
  }

  readonly #loaded = (): void => {
    // A frame loads once: at another load what is inside is not the page that got the channel.
    if (this.#channel !== undefined) {
      this.again();
      return;
    }
    const window = this.frame?.contentWindow;
    if (window == null || this.failed) return;
    this.#wait();
    const { port1, port2 } = new MessageChannel();
    this.#known = this.route;
    const start = { ...this.begin, route: this.route, host: HOST };
    // Its origin is opaque, so no address names it. The message holds only the channel.
    window.postMessage(null, '*', [port2]);
    this.#channel = new Channel(
      port1,
      this.relay,
      {
        ready: () => {
          clearTimeout(this.#timer);
          this.ready = true;
          if (!this.shown) this.#channel?.show(false);
        },
        route: (route) => {
          this.#known = route;
          this.#say('piece-route', route);
        },
        title: (title) => {
          this.#say('piece-title', title);
        },
        open: (reference) => {
          this.#say('piece-open', reference);
        },
        notice: (level, words) => {
          this.#say('piece-notice', { level, text: words });
        },
        confirm: (question) =>
          new Promise((answer) => {
            this.#say('piece-confirm', { question, answer });
          }),
        size: (height) => {
          if (this.piece.kind === 'side_panel') this.height = height;
        },
        key: (key) => {
          this.#say('piece-key', key);
        },
        stopped: this.#fail,
      },
      start,
    );
  };

  protected override updated(changes: PropertyValues<this>): void {
    if (this.#channel === undefined) return;
    if (changes.has('route') && this.route !== this.#known) {
      this.#known = this.route;
      this.#channel.send('route', { route: this.route });
    }
    if (changes.has('shown') && this.ready) this.#channel.show(this.shown);
    const before = changes.get('begin');
    if (before === undefined || before === this.begin) return;
    if (before.language === this.begin.language) {
      const { theme, density, tokens } = this.begin;
      this.#channel.send('theme', { theme, density, tokens });
    } else this.again();
  }

  /** Tells the piece that it is seen, so that it reads again what it could not. */
  seen(): void {
    if (this.ready && this.shown) this.#channel?.show(true);
  }

  override render() {
    const title = inLanguage(this.piece.title, language());
    if (this.failed) {
      return html`<div class="place">
        <mg-notice kind="error" heading=${text('piece-failed')}>
          ${text('piece-failed-more')}
          <mg-button slot="action" icon="refresh-cw" @click=${this.again}
            >${text('retry')}</mg-button
          >
        </mg-notice>
      </div>`;
    }
    return html`${keyed(
      this.turn,
      html`<iframe
        class=${this.ready ? 'ready' : ''}
        sandbox="allow-scripts"
        referrerpolicy="no-referrer"
        title=${title}
        lang=${language()}
        src=${`${this.mount}${this.piece.id}/${this.piece.document}`}
        ${this.height === 0 ? nothing : place({ 'block-size': `${this.height}px` })}
        @load=${this.#loaded}
      ></iframe>`,
    )}${
      this.ready ? nothing : html`<div class="place"><mg-skeleton lines="6"></mg-skeleton></div>`
    }`;
  }
}
