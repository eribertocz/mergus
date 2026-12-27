import { afterEach, describe, expect, test, vi } from 'vitest';
import { Events } from '../../src/frame/events';
import { EventReader, type LiveEvent, written } from '../../src/messages/events';

const event = (id: number, name = 'incident'): LiveEvent => ({ id: String(id), name, data: '{}' });

/** A server whose streams the test writes and ends. */
function server() {
  const streams: { address: string; write: (event: LiveEvent) => void; end: () => void }[] = [];
  vi.stubGlobal('fetch', (address: string) => {
    const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>();
    const writer = writable.getWriter();
    streams.push({
      address,
      write: (one) => void writer.write(new TextEncoder().encode(written(one))),
      end: () => void writer.close(),
    });
    return Promise.resolve(new Response(readable));
  });
  return streams;
}

describe('mg_req_1457', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  test('mg_req_1457_pieces_work_inside_the_sandbox: an event is written as it is read', () => {
    const one = { id: '7', name: 'published', data: 'a\nb' };
    expect(new EventReader().read(written(one))).toEqual([one]);
  });

  test('mg_req_1457_pieces_work_inside_the_sandbox: one stream for the whole page', async () => {
    const streams = server();
    const events = new Events('api', () => undefined);
    const first: string[] = [];
    const other: string[] = [];
    const leave = events.listen({ heard: ({ id }) => first.push(id) });
    events.listen({ heard: ({ id }) => other.push(id) });
    await vi.waitFor(() => {
      expect(streams).toHaveLength(1);
    });
    streams[0]?.write(event(1));
    streams[0]?.write(event(2));
    await vi.waitFor(() => {
      expect(other).toEqual(['1', '2']);
    });

    // Who comes back gets what it missed, and only that.
    leave();
    streams[0]?.write(event(3));
    await vi.waitFor(() => {
      expect(other).toEqual(['1', '2', '3']);
    });
    expect(first).toEqual(['1', '2']);
    events.listen({ heard: ({ id }) => first.push(id) }, '2');
    expect(first).toEqual(['1', '2', '3']);
    // One that is not kept any more: everything is read again.
    const names: string[] = [];
    events.listen({ heard: ({ name }) => names.push(name) }, 'long ago');
    expect(names).toEqual(['resync']);

    // The stream ends: it is opened again after the last event that came.
    streams[0]?.end();
    await vi.waitFor(
      () => {
        expect(streams.map(({ address }) => address)).toEqual(['api/events', 'api/events?after=3']);
      },
      { timeout: 3000 },
    );
    events.stop();
  });

  test('mg_req_1457_pieces_work_inside_the_sandbox: a listener that fails is alone', async () => {
    const streams = server();
    const report = vi.fn();
    vi.stubGlobal('reportError', report);
    const reached: boolean[] = [];
    const events = new Events('api', (answered) => reached.push(answered));
    const heard: string[] = [];
    const fails = (): never => {
      throw new Error('it is of the page');
    };
    events.listen({ opened: fails, heard: fails });
    events.listen({ heard: ({ id }) => heard.push(id) });
    await vi.waitFor(() => {
      expect(streams).toHaveLength(1);
    });
    streams[0]?.write(event(1));
    streams[0]?.write(event(2));
    await vi.waitFor(() => {
      expect(heard).toEqual(['1', '2']);
    });
    // The server answered, and nothing says otherwise.
    expect(reached).toEqual([true]);
    expect(report).toHaveBeenCalledTimes(3);
    events.stop();
  });

  test('mg_req_1457_pieces_work_inside_the_sandbox: it waits for a session', async () => {
    const answers = [401, 200];
    const asked = vi.fn(() =>
      Promise.resolve(new Response(new ReadableStream(), { status: answers.shift() ?? 200 })),
    );
    vi.stubGlobal('fetch', asked);
    const events = new Events('api', () => undefined);
    const opened = vi.fn();
    events.listen({ opened, heard: () => undefined });
    await vi.waitFor(() => {
      expect(asked).toHaveBeenCalledTimes(1);
    });
    await new Promise((go) => setTimeout(go, 50));
    events.resume();
    await vi.waitFor(() => {
      expect(opened).toHaveBeenCalledTimes(1);
    });
    // One that is open is not opened again.
    events.resume();
    expect(asked).toHaveBeenCalledTimes(2);
    events.stop();
  });
});
