import { html } from 'lit';
import { customElement, state } from 'lit/decorators.js';
import { change, problemOf } from '../../../src/piece/api';
import { Section } from '../../../src/piece/section';
import { startPiece } from '../../../src/piece/start';
import { text } from '../../../src/text/messages';
import '../../../src/components/button';
import '../../../src/components/code';
import '../../../src/components/field';
import '../../../src/components/panel';

/** An example of what a sandbox makes different: what is not saved, copying, a typed word. */
@customElement('sample-settings')
class SampleSettings extends Section {
  @state() private name = '';
  @state() private word = '';

  override connectedCallback(): void {
    super.connectedCallback();
    this.host.unsaved = () => this.name !== '';
  }

  async #delete(): Promise<void> {
    const question = {
      text: text('sample-delete-title'),
      confirm_label: text('sample-delete'),
      destructive: true,
    };
    if (!(await this.host.confirm(question))) return;
    try {
      await change(this.host, 'POST', '/actions/forget', { confirm: this.word });
      this.host.notice('success', text('state-ok'));
    } catch (error) {
      this.host.notice('error', problemOf(error).message);
    }
  }

  override render() {
    return this.screen(
      text('sample-settings'),
      html`<mg-panel heading=${text('sample-add')}>
          <mg-field
            id="name"
            label=${text('sample-name')}
            .value=${this.name}
            @mg-change=${(event: CustomEvent<string>) => {
              this.name = event.detail;
            }}
          ></mg-field>
          <p id="place">${text('file-place', { folder: 'data/orders/' })}</p>
          <mg-code label=${text('sample-file')} code="mergus add source orders"></mg-code>
        </mg-panel>
        <mg-panel heading=${text('sample-delete')}>
          <mg-field
            id="word"
            label=${text('sample-delete-text')}
            .value=${this.word}
            @mg-change=${(event: CustomEvent<string>) => {
              this.word = event.detail;
            }}
          ></mg-field>
          <mg-button kind="danger" ?disabled=${this.word === ''} @click=${() => void this.#delete()}
            >${text('sample-delete')}</mg-button
          >
        </mg-panel>`,
    );
  }
}

void startPiece(() => new SampleSettings());
