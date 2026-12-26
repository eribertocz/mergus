import { describe, expect, test } from 'vitest';
import { Backoff } from '../../src/messages/backoff';
import { inParts } from '../../src/piece/cut';
import { EventReader } from '../../src/messages/events';

describe('mg_req_1457', () => {
  test('mg_req_1457_pieces_work_inside_the_sandbox: it waits from 1 to 30 seconds', () => {
    const backoff = new Backoff();
    const waits = Array.from({ length: 7 }, () => backoff.next() / 1000);
    expect(waits).toEqual([1, 2, 4, 8, 16, 30, 30]);
    backoff.worked();
    expect(backoff.next()).toBe(1000);
  });

  test('mg_req_1457_pieces_work_inside_the_sandbox: events come whole, cut anywhere', () => {
    const text =
      ': open\n\nid: 1\nevent: resync\ndata: a\ndata: b\n\nid: 2\r\ndata: c\r\n\r\nid: 3\n\n';
    const whole = [
      { id: '1', name: 'resync', data: 'a\nb' },
      { id: '2', name: 'message', data: 'c' },
    ];
    for (let cut = 1; cut < text.length; cut += 1) {
      const reader = new EventReader();
      const heard = [text.slice(0, cut), text.slice(cut)].flatMap((part) => reader.read(part));
      expect(heard, `cut at ${cut}`).toEqual(whole);
    }
  });

  test('mg_req_1457_pieces_work_inside_the_sandbox: a long work is cut in parts', async () => {
    const holds: number[] = [];
    let from = performance.now();
    let turn = 0;
    const timer = setInterval(() => {
      turn += 1;
    });
    const work = (): void => {
      const end = performance.now() + 2;
      while (performance.now() < end);
    };
    await inParts(Array.from({ length: 50 }), () => {
      const now = performance.now();
      if (turn > holds.length) {
        holds.push(now - from);
        from = now;
      }
      work();
    });
    clearInterval(timer);
    expect(holds.length).toBeGreaterThan(2);
    const stop = AbortSignal.abort(new Error('stopped'));
    const long = inParts(Array.from({ length: 50 }), work, stop);
    await expect(long).rejects.toThrow('stopped');
  });
});
