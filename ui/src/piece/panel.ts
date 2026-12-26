/** Draws a part of a screen in the state it is in, so that no section writes the five again. */
import { html, nothing, type TemplateResult } from 'lit';
import type { IconName } from '../components/icons';
import { text } from '../text/messages';
import type { Part } from './part';
import '../components/button';
import '../components/panel';

/** What an empty part says: what it is for and, in `first`, the first step. */
export interface Nothing {
  readonly heading: string;
  readonly why: string;
  readonly first?: { readonly label: string; readonly icon: IconName; readonly go: () => void };
}

export interface Drawn<T> {
  readonly heading: string;
  /** The lines that the data takes, so that nothing moves when it arrives. */
  readonly lines?: number;
  readonly empty?: (data: T) => Nothing | undefined;
  readonly draw: (data: T) => unknown;
}

/** The part of a screen that shows what `part` reads. */
export function panel<T>(
  part: Part<T>,
  { heading, lines = 3, empty, draw }: Drawn<T>,
): TemplateResult {
  const { data, problem } = part;
  const none = data === undefined ? undefined : empty?.(data);
  return html`<mg-panel
    heading=${heading}
    lines=${lines}
    ?busy=${part.busy}
    error=${problem?.message ?? ''}
    where=${problem?.where ?? ''}
    empty=${none?.heading ?? ''}
    .since=${part.since}
  >
    ${data === undefined || none !== undefined ? nothing : draw(data)}
    ${problem === undefined ? nothing : html`<span slot="fix">${problem.hint}</span>`}
    <mg-button
      slot="retry"
      icon="refresh-cw"
      @click=${() => {
        void part.load(true);
      }}
      >${text('retry')}</mg-button
    >
    ${none === undefined ? nothing : html`<span slot="why">${none.why}</span>`}
    ${
      none?.first === undefined
        ? nothing
        : html`<mg-button
            slot="first"
            kind="primary"
            icon=${none.first.icon}
            @click=${none.first.go}
            >${none.first.label}</mg-button
          >`
    }
  </mg-panel>`;
}
