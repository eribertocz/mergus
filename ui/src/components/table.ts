import {
  elementScroll,
  observeElementOffset,
  observeElementRect,
  Virtualizer,
} from '@tanstack/virtual-core';
import { css, html, nothing, type PropertyValues, type TemplateResult } from 'lit';
import { customElement, property, query, state } from 'lit/decorators.js';
import { text } from '../text/messages';
import { base, MgElement } from './base';
import { place } from './place';
import './empty';
import './icon';
import './notice';
import './skeleton';

export interface Column<Row> {
  readonly key: string;
  readonly label: string;
  /** Numbers align at the end, by their digits. */
  readonly number?: boolean;
  /** The person may sort by it. */
  readonly sorts?: boolean;
  /** Part of the free width, 1 without it. */
  readonly width?: number;
  /**
   * It keeps its place on a phone, as the first column always does: the state, or what the
   * person came for. The others are then under the first. Two at most, or none can be read.
   */
  readonly stays?: boolean;
  readonly cell: (row: Row) => string | TemplateResult;
}

export interface Order {
  readonly key: string;
  readonly descending: boolean;
}

/**
 * Rows and columns. It draws only the rows in view, so a table of 10,000 scrolls as one of ten.
 * It never sorts: it asks with `mg-change` for the order the person wants.
 */
@customElement('mg-table')
export class Table<Row = unknown> extends MgElement {
  static override styles = [
    base,
    css`
      .view {
        overflow: auto;
        max-block-size: var(--mg-table-height, var(--size-class-large-height));
      }
      [role='table'] {
        min-inline-size: max-content;
        font: var(--font-size-table-value);
      }
      [role='row'] {
        display: grid;
        align-items: center;
        grid-template-columns: var(--columns);
        block-size: max(var(--mg-row), var(--mg-control));
      }
      .head {
        position: sticky;
        z-index: 1;
        inset-block-start: 0;
        background: var(--color-surface);
        color: var(--color-text-dimmed);
        box-shadow: 0 var(--stroke-1) var(--color-border);
      }
      .rows {
        position: relative;
      }
      .rows [role='row'] {
        position: absolute;
        inset-inline: 0;
        inset-block-start: 0;
        border-radius: var(--radius-mark);
      }
      .rows [role='row']:hover {
        background: var(--color-surface-dimmed);
      }
      .rows [role='row'][aria-selected='true'] {
        background: var(--color-selection);
      }
      [role='cell'],
      [role='columnheader'] {
        overflow: hidden;
        padding-inline: var(--space-12);
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      /* What a name opens starts where the title of its column does, with room for its ring. */
      [role='cell'] > mg-button[kind='plain'] {
        margin-inline: calc(var(--space-8) * -1);
      }
      .under {
        display: none;
        overflow: hidden;
        color: var(--color-text-dimmed);
        font: var(--font-size-label);
        text-overflow: ellipsis;
      }
      .under > * {
        font: inherit;
      }
      @media (width < 640px) {
        [role='table'] {
          min-inline-size: 0;
        }
        [role='row'] {
          grid-template-columns: var(--columns-phone);
          block-size: var(--row-comfortable);
        }
        .goes {
          display: none;
        }
        .under {
          display: block;
        }
        /* A row is as high as its lines: nothing of it is cut. */
        .rows [role='row'] {
          block-size: auto;
          min-block-size: var(--row-comfortable);
          padding-block: var(--space-8);
        }
        [role='cell'] {
          overflow-wrap: anywhere;
          white-space: normal;
        }
      }
      .number {
        text-align: end;
        font-variant-numeric: tabular-nums;
      }
      button {
        display: inline-flex;
        align-items: center;
        gap: var(--space-4);
        min-block-size: var(--mg-control);
        padding: var(--space-4) 0;
        border: 0;
        background: transparent;
        cursor: pointer;
      }
      button:hover {
        color: var(--color-text);
      }
      button:focus-visible,
      .view:focus-visible {
        outline-offset: calc(var(--stroke-focus) * -1);
      }
      button:active {
        transform: scale(0.97);
      }
    `,
  ];

  @property() label = '';
  @property({ attribute: false }) columns: readonly Column<Row>[] = [];
  @property({ attribute: false }) rows: readonly Row[] = [];
  @property({ attribute: false }) order: Order | undefined;
  @property({ type: Number }) selected = -1;
  @property({ type: Boolean, reflect: true }) busy = false;
  @property() error = '';
  @query('.view') private readonly view!: HTMLElement | null;
  @state() private drawn = 0;

  readonly #virtual = new Virtualizer<HTMLElement, HTMLElement>({
    count: 0,
    getScrollElement: () => this.view,
    estimateSize: () => this.#rowSize(),
    observeElementRect,
    observeElementOffset,
    scrollToFn: elementScroll,
    overscan: 8,
    onChange: () => {
      this.drawn += 1;
    },
  });
  #leave: (() => void) | undefined;
  /** On a phone each row has its own height. */
  readonly #phone = matchMedia('(width < 640px)');
  #size = 0;
  #head: HTMLElement | null = null;
  /** The density, the width of the page and the finger change the height of a row. */
  readonly #resized = new ResizeObserver(() => {
    if (this.#size === 0 || this.#head?.offsetHeight === this.#size) return;
    this.#size = 0;
    this.#virtual.measure();
  });

  readonly #turned = (): void => {
    this.#size = 0;
    this.#virtual.measure();
  };

  #rowSize(): number {
    if (this.#size === 0) {
      this.#size = this.#head?.offsetHeight ?? 0;
    }
    return this.#size || 1;
  }

  override connectedCallback(): void {
    super.connectedCallback();
    this.#phone.addEventListener('change', this.#turned);
    this.requestUpdate();
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#phone.removeEventListener('change', this.#turned);
    this.#leave?.();
    this.#leave = undefined;
    this.#watch(null);
  }

  #watch(head: HTMLElement | null): void {
    if (head === this.#head) return;
    this.#resized.disconnect();
    this.#head = head;
    if (head !== null) this.#resized.observe(head);
  }

  protected override updated(changes: PropertyValues<this>): void {
    this.#watch(this.renderRoot.querySelector<HTMLElement>('.head'));
    const count = this.view === null ? 0 : this.rows.length;
    if (changes.has('rows') || this.#virtual.options.count !== count) {
      this.#size = 0;
      this.#virtual.setOptions({ ...this.#virtual.options, count });
      this.#virtual.measure();
    }
    this.#leave ??= this.#virtual._didMount();
    this.#virtual._willUpdate();
    if (!this.#phone.matches) return;
    for (const row of this.renderRoot.querySelectorAll<HTMLElement>('.rows [role="row"]')) {
      this.#virtual.measureElement(row);
    }
  }

  #sort(column: Column<Row>): void {
    const again = this.order?.key === column.key;
    const order: Order = { key: column.key, descending: again && !this.order?.descending };
    this.changed(order);
  }

  /** The class of the cells of a column, by its place. */
  #kind(column: Column<Row>, index: number): string {
    const goes = index > 0 && column.stays !== true ? 'goes' : '';
    return `${goes} ${column.number === true ? 'number' : ''}`.trim();
  }

  /** What goes under the first cell on a phone: the columns that do not stay, with their name. */
  #under(row: Row): TemplateResult | typeof nothing {
    const gone = this.columns.filter((column, index) => index > 0 && column.stays !== true);
    if (gone.length === 0) return nothing;
    return html`<span class="under"
      >${gone.map(
        (column, index) => html`${index === 0 ? '' : ' · '}${column.label} ${column.cell(row)}`,
      )}</span
    >`;
  }

  #title(column: Column<Row>, index: number): TemplateResult {
    const order = this.order?.key === column.key ? this.order : undefined;
    const icon = order?.descending === true ? 'arrow-down' : 'arrow-up';
    const sorted = order?.descending === true ? 'descending' : 'ascending';
    return html`<span
      role="columnheader"
      class=${this.#kind(column, index)}
      aria-sort=${order === undefined ? nothing : sorted}
      >${
        column.sorts === true
          ? html`<button
              type="button"
              @click=${() => {
                this.#sort(column);
              }}
            >
              ${column.label}${order === undefined ? nothing : html`<mg-icon name=${icon}></mg-icon>`}
            </button>`
          : column.label
      }</span
    >`;
  }

  #row(index: number, start: number): TemplateResult | typeof nothing {
    const row = this.rows[index];
    if (row === undefined) return nothing;
    return html`<div
      role="row"
      data-index=${index}
      aria-rowindex=${index + 2}
      aria-selected=${index === this.selected ? 'true' : nothing}
      ${place({ transform: `translateY(${start}px)` })}
    >
      ${this.columns.map(
        (column, at) =>
          html`<span role="cell" class=${this.#kind(column, at)}
            >${column.cell(row)}${at === 0 ? this.#under(row) : nothing}</span
          >`,
      )}
    </div>`;
  }

  override render() {
    if (this.error !== '') {
      return html`<mg-notice kind="error" heading=${this.error}>
        <slot name="fix"></slot><slot name="retry" slot="action"></slot>
      </mg-notice>`;
    }
    if (this.busy) return html`<mg-skeleton lines="6"></mg-skeleton>`;
    if (this.rows.length === 0) {
      return html`<slot name="empty"
        ><mg-empty heading=${text('table-empty')}>${text('table-empty-more')}</mg-empty></slot
      >`;
    }
    const columns = this.columns
      .map((column) => `minmax(var(--size-class-small-height), ${column.width ?? 1}fr)`)
      .join(' ');
    const stay = this.columns.filter((column, index) => index === 0 || column.stays === true);
    const phone = `repeat(${stay.length}, minmax(0, 1fr))`;
    return html`<div class="view" tabindex="0" role="group" aria-label=${this.label}>
      <div
        role="table"
        aria-label=${this.label}
        aria-rowcount=${this.rows.length + 1}
        ${place({ '--columns': columns, '--columns-phone': phone })}
      >
        <div role="rowgroup" class="head">
          <div role="row">${this.columns.map((column, index) => this.#title(column, index))}</div>
        </div>
        <div
          role="rowgroup"
          class="rows"
          data-drawn=${this.drawn}
          ${place({ 'block-size': `${this.#virtual.getTotalSize()}px` })}
        >
          ${this.#virtual.getVirtualItems().map((item) => this.#row(item.index, item.start))}
        </div>
      </div>
    </div>`;
  }
}
