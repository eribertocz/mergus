/** Server-Sent Events as text, which the frame and the pieces read (MG-REQ-1432). */
export interface LiveEvent {
  readonly id: string;
  /** Its name; `resync` says that events were lost, and that everything is read again. */
  readonly name: string;
  readonly data: string;
}

/** Reads Server-Sent Events from text that comes in parts. */
export class EventReader {
  #rest = '';

  read(part: string): LiveEvent[] {
    const blocks = (this.#rest + part).replace(/\r\n|\r(?!$)/g, '\n').split('\n\n');
    this.#rest = blocks.pop() ?? '';
    return blocks.flatMap((block) => {
      const fields: Record<string, string[]> = {};
      for (const line of block.split('\n')) {
        const [, name = '', value = ''] = /^([^:]*):? ?(.*)$/.exec(line) ?? [];
        // A line that starts with a colon only keeps the stream open.
        if (name !== '') (fields[name] ??= []).push(value);
      }
      const { id = [''], event = ['message'], data } = fields;
      if (data === undefined) return [];
      return [{ id: id.at(-1) ?? '', name: event.at(-1) ?? '', data: data.join('\n') }];
    });
  }
}

/** The text of an event, as a stream has it. */
export function written({ id, name, data }: LiveEvent): string {
  const lines = data.split('\n').map((line) => `data: ${line}`);
  return [...(id === '' ? [] : [`id: ${id}`]), `event: ${name}`, ...lines, '', ''].join('\n');
}
