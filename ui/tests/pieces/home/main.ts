import { html } from 'lit';
import { customElement } from 'lit/decorators.js';
import { panel } from '../../../src/piece/panel';
import { Section } from '../../../src/piece/section';
import { startPiece } from '../../../src/piece/start';
import { text } from '../../../src/text/messages';
import '../../../src/components/button';
import '../../../src/components/notice';
import '../../../src/components/time';

interface Status {
  readonly loaded_at: string;
  readonly problems: readonly { readonly run: string }[];
}

/** An example of Home: the worst news first, in one part. */
@customElement('sample-home')
class SampleHome extends Section {
  readonly status = this.reads((signal) => this.read<Status>('/status', {}, signal));

  override render() {
    return this.screen(
      text('sample-home'),
      panel(this.status, {
        heading: text('sample-stored'),
        empty: ({ problems }) =>
          problems.length > 0
            ? undefined
            : { heading: text('sample-no-incidents'), why: text('sample-no-incidents-more') },
        draw: ({ problems, loaded_at: loaded }) =>
          problems.map(
            ({ run }) =>
              html`<mg-notice kind="error" heading=${text('sample-failed')}
                >${text('sample-failed-fix')}<br /><mg-time value=${loaded}></mg-time
                ><mg-button
                  slot="action"
                  @click=${() => {
                    this.host.open(run);
                  }}
                  >${text('sample-runs')}</mg-button
                ></mg-notice
              >`,
          ),
      }),
    );
  }
}

void startPiece(() => new SampleHome());
