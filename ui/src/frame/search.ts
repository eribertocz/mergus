import { css, html, nothing, type PropertyValues } from 'lit';
import { customElement, property, query, state } from 'lit/decorators.js';
import { base, MgElement, moved } from '../components/base';
import type { IconName } from '../components/icons';
import { overlay } from '../components/overlay';
import type { SearchEntry } from '../messages/messages';
import { name, rank } from '../search/match';
import { text } from '../text/messages';
import '../components/icon';

/** Something the search finds, and where it is. */
export interface Found {
  /** A stable reference, or an address of the page. */
  readonly to: string;
  readonly title: string;
  readonly kind: string;
  readonly summary?: string;
}

const KINDS: Readonly<Record<string, { readonly icon: IconName; readonly label: () => string }>> = {
  source: { icon: 'plug', label: () => text('kind-source') },
  raw: { icon: 'table-2', label: () => text('kind-raw') },
  model: { icon: 'boxes', label: () => text('kind-model') },
  gold: { icon: 'table-2', label: () => text('kind-gold') },
  column: { icon: 'columns-3', label: () => text('kind-column') },
  run: { icon: 'chart-gantt', label: () => text('kind-run') },
  incident: { icon: 'triangle-alert', label: () => text('kind-incident') },
  environment: { icon: 'layers', label: () => text('kind-environment') },
  section: { icon: 'arrow-right', label: () => text('kind-section') },
  action: { icon: 'zap', label: () => text('kind-action') },
};

/** What a search shows at most: more is another word to write, not a list to read. */
const MOST = 20;
/** The place of what only the server found: after every name that the frame ranks. */
const LAST = 4;

/**
 * The search over the page (MG-REQ-1442.3). The sections and the actions are found at once, and
 * what the project has when it answers. What the person picks is told, never done.
 */
@customElement('mg-search')
export class Search extends MgElement {
  static override styles = [
    base,
    overlay,
    css`
      dialog {
        inset-block-start: var(--space-48);
        /* Its top stays where it is: only its height follows what it finds. */
        margin-block: 0 auto;
        flex-direction: column;
        inline-size: min(var(--size-class-large-width), calc(100vw - var(--space-32)));
        max-block-size: calc(100dvh - var(--space-48) * 2);
        padding: 0;
        overflow: hidden;
      }
      dialog[open] {
        display: flex;
      }
      dialog::backdrop {
        background: var(--color-scrim);
      }
      .field {
        display: flex;
        align-items: center;
        gap: var(--space-12);
        padding: var(--space-12) var(--space-16);
        border-block-end: var(--stroke-1) solid var(--color-border);
      }
      input {
        flex: 1;
        min-inline-size: 0;
        min-block-size: var(--mg-control);
        border: 0;
        outline: 0;
        background: transparent;
      }
      input:focus-visible {
        outline: 0;
      }
      input::placeholder {
        color: var(--color-text-dimmed);
        opacity: 1;
      }
      /* The field has the focus while the list is open: its row says it. */
      .field:has(:focus-visible) {
        box-shadow: inset 0 calc(var(--stroke-focus) * -1) var(--color-focus);
      }
      ul {
        margin: 0;
        padding: var(--space-8);
        overflow-y: auto;
        list-style: none;
      }
      li {
        position: relative;
        display: grid;
        grid-template-columns: auto minmax(0, 1fr) auto;
        align-items: center;
        column-gap: var(--space-12);
        min-block-size: var(--row-comfortable);
        padding: var(--space-4) var(--space-12);
        border-radius: var(--radius-control);
        cursor: pointer;
      }
      li[aria-selected='true'] {
        background: var(--color-selection);
      }
      /* Its ground alone does not tell it in every theme. */
      li[aria-selected='true']::before {
        content: '';
        position: absolute;
        inset-block: var(--space-4);
        inset-inline-start: 0;
        inline-size: var(--space-4);
        border-radius: var(--radius-mark);
        background: var(--color-focus);
      }
      li[aria-selected='true'] small {
        color: var(--color-text);
      }
      span {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      small {
        font: var(--font-size-label);
        color: var(--color-text-dimmed);
      }
      p {
        margin: 0;
        padding: var(--space-16);
        color: var(--color-text-dimmed);
      }
    `,
  ];

  @property({ type: Boolean, reflect: true }) open = false;
  /** The sections and the actions. */
  @property({ attribute: false }) own: readonly Found[] = [];
  /** Asks the project. */
  @property({ attribute: false }) ask: (
    words: string,
    signal: AbortSignal,
  ) => Promise<readonly SearchEntry[]> = () => Promise.resolve([]);
  @state() private words = '';
  @state() private entries: readonly SearchEntry[] = [];
  /** `true` until the project answers what is written now. */
  @state() private waits = false;
  @state() private failed = false;
  @state() private index = 0;
  @query('dialog') private readonly dialog!: HTMLDialogElement;
  @query('input') private readonly input!: HTMLInputElement;
  #running: AbortController | undefined;

  protected override updated(changes: PropertyValues<this>): void {
    if (changes.has('open') && this.open !== this.dialog.open) {
      if (this.open) {
        this.#write('');
        this.dialog.showModal();
        this.input.focus();
      } else this.dialog.close();
    }
    this.renderRoot.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  }

  /** Closes at once: a key that opens it again may come before the event of the window. */
  readonly #close = (event?: Event): void => {
    event?.preventDefault();
    if (!this.open) return;
    this.#running?.abort();
    this.open = false;
    this.dialog.close();
    this.changed(false);
  };

  readonly #closed = (): void => {
    if (!this.dialog.open) this.#close();
  };

  readonly #outside = (event: MouseEvent): void => {
    if (event.target === this.dialog) this.#close();
  };

  readonly #input = (): void => {
    this.#write(this.input.value);
  };

  #write(words: string): void {
    this.words = words;
    this.index = 0;
    this.#running?.abort();
    this.waits = words.trim() !== '';
    this.failed = false;
    if (this.waits) void this.#read(words);
    else this.entries = [];
  }

  async #read(words: string): Promise<void> {
    const own = new AbortController();
    this.#running = own;
    let entries: readonly SearchEntry[] = [];
    let failed = false;
    try {
      entries = await this.ask(words, own.signal);
    } catch {
      failed = true;
    }
    if (own.signal.aborted) return;
    this.entries = entries;
    this.failed = failed;
    this.waits = false;
  }

  /**
   * What answers, the best first. Until the answer for these words comes,
   * of what came for the ones of before only what matches stays.
   */
  #found(): readonly Found[] {
    if (this.words.trim() === '') return this.own.filter(({ kind }) => kind === 'action');
    const asked = name(this.words);
    const own = this.own.flatMap((one) => {
      const place = rank(asked, name(one.title));
      return place === undefined ? [] : [{ one, place }];
    });
    const entries = this.entries.flatMap(({ reference, title, kind, summary }) => {
      const place = rank(asked, name(title)) ?? (this.waits ? undefined : LAST);
      const one = { to: reference, title, kind, ...(summary === undefined ? {} : { summary }) };
      return place === undefined ? [] : [{ one, place }];
    });
    return [...own, ...entries]
      .toSorted((left, right) => left.place - right.place)
      .slice(0, MOST)
      .map(({ one }) => one);
  }

  #pick(found: Found | undefined): void {
    if (found === undefined || !this.open) return;
    this.#close();
    this.dispatchEvent(new CustomEvent('mg-pick', { detail: found }));
  }

  readonly #key = (event: KeyboardEvent): void => {
    const found = this.#found();
    if (event.key === 'Enter') {
      event.preventDefault();
      this.#pick(found[this.index]);
      return;
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    event.preventDefault();
    this.index = moved(event.key, this.index, Math.max(1, found.length)) ?? 0;
  };

  #option(found: Found, index: number) {
    const kind = KINDS[found.kind];
    return html`<li
      id=${`option-${index}`}
      role="option"
      aria-selected=${index === this.index ? 'true' : 'false'}
      @pointermove=${() => {
        this.index = index;
      }}
      @click=${() => {
        this.#pick(found);
      }}
    >
      <mg-icon size="20" name=${kind?.icon ?? 'circle-dashed'}></mg-icon>
      <span
        >${found.title}${
          found.summary === undefined ? nothing : html` <small>${found.summary}</small>`
        }</span
      >
      <small>${kind?.label() ?? found.kind}</small>
    </li>`;
  }

  override render() {
    // While it leaves it still shows what it had.
    const found = this.#found();
    const none = this.words.trim() !== '' && found.length === 0 && !this.waits;
    return html`<dialog
      class="over"
      aria-label=${text('search')}
      @cancel=${this.#close}
      @close=${this.#closed}
      @click=${this.#outside}
    >
      <div class="field">
        <mg-icon size="20" name="search"></mg-icon>
        <input
          type="text"
          role="combobox"
          aria-label=${text('search')}
          aria-expanded=${found.length > 0 ? 'true' : 'false'}
          aria-controls="list"
          aria-autocomplete="list"
          aria-activedescendant=${found.length > 0 ? `option-${this.index}` : nothing}
          autocomplete="off"
          spellcheck="false"
          placeholder=${text('search-hint')}
          .value=${this.words}
          @input=${this.#input}
          @keydown=${this.#key}
        />
      </div>
      <ul id="list" role="listbox" aria-label=${text('search')} ?hidden=${found.length === 0}>
        ${found.map((one, index) => this.#option(one, index))}
      </ul>
      ${none ? html`<p>${text('search-none')}<br />${text('search-none-more')}</p>` : nothing}
      ${this.failed ? html`<p>${text('search-failed')}</p>` : nothing}
      <div class="hidden" role="status">
        ${this.waits || this.words === '' ? nothing : text('search-found', { count: found.length })}
      </div>
    </dialog>`;
  }
}
