import { html } from 'lit';
import { customElement } from 'lit/decorators.js';
import type { Column } from '../../../src/components/table';
import { panel } from '../../../src/piece/panel';
import { Section } from '../../../src/piece/section';
import { text } from '../../../src/text/messages';
import '../../../src/components/button';
import '../../../src/components/table';

/** A row of an example list. */
export interface Row {
  readonly name: string;
  readonly reference: string;
  readonly rows: number;
}

/** An example section: one list, enough to open it in a host. */
@customElement('sample-list')
export class SampleList extends Section {
  path = '';
  heading = '';
  readonly rows = this.reads((signal) =>
    this.read<{ readonly items: readonly Row[] }>(this.path, {}, signal).then(({ items }) => items),
  );

  override render() {
    const columns: readonly Column<Row>[] = [
      {
        key: 'name',
        label: text('sample-name'),
        cell: (row) =>
          html`<mg-button
            kind="plain"
            @click=${() => {
              this.host.open(row.reference);
            }}
            >${row.name}</mg-button
          >`,
      },
      {
        key: 'rows',
        label: text('sample-rows'),
        number: true,
        stays: true,
        cell: (row) => row.rows.toLocaleString(this.host.start.formats),
      },
    ];
    return this.screen(
      this.heading,
      panel(this.rows, {
        heading: this.host.route.path === '/' ? text('sample-stored') : this.host.route.path,
        lines: 6,
        empty: (rows) =>
          rows.length > 0
            ? undefined
            : { heading: text('table-empty'), why: text('table-empty-more') },
        draw: (rows) =>
          html`<mg-table label=${this.heading} .columns=${columns} .rows=${rows}></mg-table>`,
      }),
    );
  }
}
