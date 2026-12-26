import { describe, expect, test } from 'vitest';
import { check } from '../../scripts/checks';
import { type Code, hostError, requestId } from '../../src/frame/errors';
import {
  checkMessage,
  type FromHost,
  isEntry,
  MESSAGE_LIMIT,
  size,
  write,
} from '../../src/messages/messages';
import { document, files } from './sources';

const KIT = 'contracts/ceyx/test-kit';
const CONTRACTS = ['ceyx.ui_manifest', 'ceyx.ui_message', 'ceyx.search_entry', 'ceyx.error'];

const cases = (contract: string) =>
  Object.entries(
    document(`${KIT}/${contract}/expected.json`) as Record<
      string,
      { code: string; pointer: string }
    >,
  ).map(([file, found]) => ({ file, found, value: document(`${KIT}/${contract}/${file}`) }));

describe('mg_req_1441', () => {
  test.each(CONTRACTS)('mg_req_1441_piece_messages_validated: the test kit of %s', (contract) => {
    const examples = files(`contracts/ceyx/examples/${contract}`);
    expect(examples.length).toBeGreaterThan(0);
    for (const path of examples) expect(check(contract, document(path)), path).toEqual([]);
    expect(cases(contract).length).toBeGreaterThan(1);
    for (const { file, found, value } of cases(contract)) {
      expect(check(contract, value), file).toContainEqual(found);
    }
  });

  test('mg_req_1441_piece_messages_validated: the code of the browser finds the same', () => {
    for (const { file, found, value } of cases('ceyx.ui_message')) {
      expect(checkMessage(value), file).toContainEqual(found);
    }
    for (const path of files('contracts/ceyx/examples/ceyx.ui_message')) {
      expect(checkMessage(document(path)), path).toEqual([]);
    }
    const entry = document('contracts/ceyx/examples/ceyx.search_entry/run.json');
    expect(isEntry(entry)).toBe(true);
    expect(isEntry({ ...entry, kind: 7 })).toBe(false);
  });

  test('mg_req_1441_piece_messages_validated: a message has a depth and a size', () => {
    let deep: unknown = 'end';
    for (let level = 0; level < 9; level += 1) deep = { a: deep };
    const message = write<FromHost>('h1', 'part', { body: deep } as never);
    expect(checkMessage(message)).not.toEqual([]);
    expect(size({ body: 'a'.repeat(MESSAGE_LIMIT) })).toBeGreaterThan(MESSAGE_LIMIT);
    expect(size(1n)).toBeUndefined();
    expect(size(undefined)).toBeUndefined();
  });

  test('mg_req_1441_piece_messages_validated: the errors of the host are of the contract', () => {
    const codes: Code[] = [
      'CYX_HOST_MESSAGE_REFUSED',
      'CYX_HOST_REQUEST_REFUSED',
      'CYX_HOST_REQUEST_TOO_LARGE',
      'CYX_HOST_TOO_MANY_MESSAGES',
      'CYX_HOST_MODULE_UNAVAILABLE',
      'CYX_HOST_MODULE_TIMEOUT',
      'CYX_HOST_REFERENCE_INVALID',
    ];
    for (const code of codes) expect(check('ceyx.error', hostError(code)), code).toEqual([]);
    const found = hostError('CYX_HOST_MESSAGE_REFUSED', [
      { code: 'CYX_CON_LIMIT', pointer: '/body/text' },
    ]);
    expect(check('ceyx.error', found)).toEqual([]);
    expect(found.findings?.[0]?.location).toEqual({ pointer: '/body/text' });
    expect(checkMessage(write<FromHost>('h2', 'failed', { error: found }, 'p1'))).toEqual([]);
    expect(requestId()).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-/);
    expect(requestId()).not.toBe(requestId());
  });
});
