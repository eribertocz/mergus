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
        block-size: var(--mg-row);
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
      .number {
        text-align: end;
        font-variant-numeric: tabular-nums;
      }
      button {
        display: inline-flex;
        align-items: center;
        gap: var(--space-4);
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
  #size = 0;

  #rowSize(): number {
    if (this.#size === 0) {
      this.#size = this.renderRoot.querySelector<HTMLElement>('.head')?.offsetHeight ?? 0;
    }
    return this.#size || 1;
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.#leave?.();
    this.#leave = undefined;
  }

  protected override updated(changes: PropertyValues<this>): void {
    const count = this.view === null ? 0 : this.rows.length;
    if (changes.has('rows') || this.#virtual.options.count !== count) {
      this.#size = 0;
      this.#virtual.setOptions({ ...this.#virtual.options, count });
      this.#virtual.measure();
    }
    this.#leave ??= this.#virtual._didMount();
    this.#virtual._willUpdate();
  }

  #sort(column: Column<Row>): void {
    const again = this.order?.key === column.key;
    const order: Order = { key: column.key, descending: again && !this.order?.descending };
    this.changed(order);
  }

  #head(column: Column<Row>): TemplateResult {
    const order = this.order?.key === column.key ? this.order : undefined;
    const icon = order?.descending === true ? 'arrow-down' : 'arrow-up';
    const sorted = order?.descending === true ? 'descending' : 'ascending';
    return html`<span
      role="columnheader"
      class=${column.number === true ? 'number' : ''}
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

  #row(index: number, start: number, columns: string): TemplateResult | typeof nothing {
    const row = this.rows[index];
    if (row === undefined) return nothing;
    return html`<div
      role="row"
      aria-rowindex=${index + 2}
      aria-selected=${index === this.selected ? 'true' : nothing}
      ${place({ transform: `translateY(${start}px)`, 'grid-template-columns': columns })}
    >
      ${this.columns.map(
        (column) =>
          html`<span role="cell" class=${column.number === true ? 'number' : ''}
            >${column.cell(row)}</span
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
    return html`<div class="view" tabindex="0" role="group" aria-label=${this.label}>
      <div role="table" aria-label=${this.label} aria-rowcount=${this.rows.length + 1}>
        <div role="rowgroup" class="head">
          <div role="row" ${place({ 'grid-template-columns': columns })}>
            ${this.columns.map((column) => this.#head(column))}
          </div>
        </div>
        <div
          role="rowgroup"
          class="rows"
          data-drawn=${this.drawn}
          ${place({ 'block-size': `${this.#virtual.getTotalSize()}px` })}
        >
          ${this.#virtual
            .getVirtualItems()
            .map((item) => this.#row(item.index, item.start, columns))}
        </div>
      </div>
    </div>`;
  }
}
