/** The errors a host gives a piece: the codes of Ceyx (its `spec/contracts/host.md`). */
import type { Finding, HostError } from '../messages/messages';

/** The class and the message of each code. */
const CODES = {
  CYX_HOST_MESSAGE_REFUSED: ['invalid_document', 'The message is not valid.'],
  CYX_HOST_REQUEST_REFUSED: ['not_allowed', 'This request is not allowed.'],
  CYX_HOST_REQUEST_TOO_LARGE: ['limit', 'The request is larger than the limit.'],
  CYX_HOST_TOO_MANY_MESSAGES: ['too_many_requests', 'Too many requests. Try again in a moment.'],
  CYX_HOST_MODULE_UNAVAILABLE: [
    'unavailable',
    'This part of the application is not available now.',
  ],
  CYX_HOST_MODULE_TIMEOUT: ['timeout', 'This part of the application took too long to answer.'],
  CYX_HOST_REFERENCE_INVALID: ['invalid_document', 'The reference is not valid.'],
  CYX_CON_FIELD_MISSING: ['invalid_document', 'A field is missing.'],
  CYX_CON_UNKNOWN_FIELD: [
    'invalid_document',
    'The document has a field the contract does not have.',
  ],
  CYX_CON_LIMIT: ['invalid_document', 'A value is over its limit.'],
  CYX_CON_NUMBER_INVALID: ['invalid_document', 'A number is not valid.'],
  CYX_CON_VALUE_INVALID: ['invalid_document', 'A value is not valid.'],
} as const;

export type Code = keyof typeof CODES;

/** An identifier in the form of UUID version 7: its time, then random bits. */
export function requestId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  new DataView(bytes.buffer).setBigUint64(0, BigInt(Date.now()) << 16n);
  const random = crypto.getRandomValues(new Uint8Array(2));
  bytes[6] = 0x70 | ((random[0] ?? 0) & 0x0f);
  bytes[7] = random[1] ?? 0;
  bytes[8] = 0x80 | ((bytes[8] ?? 0) & 0x3f);
  const hex = [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('');
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
}

/** The error `code`, with what is wrong in the message when that is known. */
export function hostError(
  code: Code,
  found: readonly Finding[] = [],
  request = requestId(),
): HostError {
  const [kind, message] = CODES[code];
  const waits = kind === 'too_many_requests' || kind === 'unavailable';
  return {
    contract: 'ceyx.error',
    contract_version: '1.0.0',
    code,
    class: kind,
    source: 'ceyx',
    message,
    request_id: request,
    ...(waits ? { retry_after_seconds: 1 } : {}),
    ...(found.length === 0
      ? {}
      : {
          findings: found.slice(0, 100).map((one) => ({
            ...hostError(one.code, [], request),
            location: { pointer: one.pointer },
          })),
        }),
  };
}
