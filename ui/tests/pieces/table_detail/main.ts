import { html, nothing } from 'lit';
import { customElement } from 'lit/decorators.js';
import { panel } from '../../../src/piece/panel';
import { Section } from '../../../src/piece/section';
import { startPiece } from '../../../src/piece/start';
import { text } from '../../../src/text/messages';
import type { Row } from '../shared/list';

/** An example of a panel beside a section: one table. */
@customElement('sample-table-detail')
class SampleTableDetail extends Section {
  readonly table = this.reads((signal) =>
    this.read<Row>(`/tables/${this.host.route.path.split('/').at(-1) ?? ''}`, {}, signal),
  );

  override render() {
    return html`${panel(this.table, {
      heading: text('sample-rows'),
      draw: ({ name, rows }) =>
        html`<p>${name}: ${rows}</p>
          ${nothing}`,
    })}`;
  }
}

void startPiece(() => new SampleTableDetail(), true);
