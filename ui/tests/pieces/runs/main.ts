import { html } from 'lit';
import { customElement, state } from 'lit/decorators.js';
import type { State } from '../../../src/components/status';
import type { Column } from '../../../src/components/table';
import { change, problemOf } from '../../../src/piece/api';
import { follow } from '../../../src/piece/events';
import { panel } from '../../../src/piece/panel';
import { Section } from '../../../src/piece/section';
import { startPiece } from '../../../src/piece/start';
import { text } from '../../../src/text/messages';
import '../../../src/components/button';
import '../../../src/components/checkbox';
import '../../../src/components/status';
import '../../../src/components/table';
import '../../../src/components/time';
import '../../../src/components/unknown';

interface Run {
  readonly run_id: string;
  readonly state: State;
  readonly started_at: string;
  /** Not known while it goes on. */
  readonly rows: number | null;
}

/** An example of Runs: a list that live events change, a filter, one run and one action. */
@customElement('sample-runs')
class SampleRuns extends Section {
  readonly runs = this.reads((signal) => {
    const { path, filters } = this.host.route;
    if (path !== '/') return this.read<Run>(`/runs${path}`, {}, signal).then((run) => [run]);
    const query = { state: filters['state'] ?? '' };
    return this.read<{ readonly items: readonly Run[] }>('/runs', query, signal).then(
      ({ items }) => items,
    );
  });
  /** The events that came, by their identifiers. */
  @state() heard: readonly string[] = [];
  #shows = '';

  override connectedCallback(): void {
    super.connectedCallback();
    follow(this.host, '/events', (event) => {
      this.heard = [...this.heard, event.id];
      void this.runs.load(event.name === 'resync');
    });
  }

  protected override routed(): void {
    const { path, filters } = this.host.route;
    const shows = `${path} ${filters['state'] ?? ''}`;
    if (this.#shows !== '' && this.#shows !== shows) void this.runs.load(true);
    this.#shows = shows;
    if (filters['do'] === 'run') void this.#run();
  }

  /** The search or a link opens the question; only its answer runs anything. */
  async #run(): Promise<void> {
    const { do: asked, ...filters } = this.host.route.filters;
    if (asked !== undefined) this.host.go({ filters });
    const question = {
      text: text('sample-run-question'),
      confirm_label: text('sample-run-now'),
      destructive: false,
    };
    if (!(await this.host.confirm(question))) return;
    try {
      const key = crypto.randomUUID();
      await change(this.host, 'POST', '/actions/run', { idempotency_key: key });
      this.host.notice('success', text('state-running'));
    } catch (error) {
      this.host.notice('error', problemOf(error).message);
    }
  }

  override render() {
    const columns: readonly Column<Run>[] = [
      {
        key: 'started_at',
        label: text('sample-runs'),
        width: 2,
        cell: (run) => html`<mg-time value=${run.started_at}></mg-time>`,
      },
      {
        key: 'state',
        label: text('sample-state'),
        stays: true,
        cell: (run) => html`<mg-status state=${run.state}></mg-status>`,
      },
      {
        key: 'rows',
        label: text('sample-rows'),
        number: true,
        cell: (run) =>
          run.rows === null
            ? html`<mg-unknown reason=${text('state-running')}></mg-unknown>`
            : run.rows.toLocaleString(this.host.start.formats),
      },
    ];
    const failed = this.host.route.filters['state'] === 'failed';
    return this.screen(
      text('sample-runs'),
      html`${
          // A part with nothing has this button as its first step.
          this.host.may('operate') && this.runs.data?.length !== 0
            ? html`<div>
                <mg-button kind="primary" icon="play" @click=${() => void this.#run()}
                  >${text('sample-run-now')}</mg-button
                >
              </div>`
            : ''
        }
        <mg-checkbox
          now
          label=${text('state-failed')}
          ?checked=${failed}
          @mg-change=${(event: CustomEvent<boolean>) => {
            this.host.go({ filters: event.detail ? { state: 'failed' } : {} });
          }}
        ></mg-checkbox>
        ${panel(this.runs, {
          heading: text('sample-runs'),
          lines: 4,
          empty: (runs) =>
            runs.length > 0
              ? undefined
              : {
                  heading: text('table-empty'),
                  why: text('sample-runs-more'),
                  first: {
                    label: text('sample-run-now'),
                    icon: 'play',
                    go: () => void this.#run(),
                  },
                },
          draw: (runs) =>
            html`<mg-table
              label=${text('sample-runs')}
              .columns=${columns}
              .rows=${runs}
            ></mg-table>`,
        })}`,
    );
  }
}

void startPiece(() => new SampleRuns());
