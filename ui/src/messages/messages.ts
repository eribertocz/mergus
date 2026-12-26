/** The messages between a piece and its host (MG-REQ-1441): `ceyx.ui_message`, as Ceyx has it. */
import { entry, message } from 'virtual:ceyx-checks';
import type { Density, Theme, Tokens } from '../tokens/tokens';
import { type Finding, findings } from './findings';

export type { Finding } from './findings';

/** The version of the contracts of the host that Mergus follows. */
export const HOST = 1;

export interface Start {
  readonly language: string;
  readonly formats: string;
  readonly theme: Theme;
  readonly density: Density;
  readonly tokens: Tokens;
  readonly fonts: readonly string[];
  readonly route: string;
  readonly permissions: readonly string[];
  readonly host: number;
}

export type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

export interface Ask {
  readonly method: Method;
  readonly path: string;
  readonly query?: readonly { readonly name: string; readonly value: string }[];
  readonly content_type?: string;
  readonly body?: string;
}

export interface Question {
  readonly text: string;
  readonly confirm_label: string;
  readonly destructive: boolean;
}

export type Level = 'info' | 'success' | 'warning' | 'error';

export interface Key {
  readonly key: string;
  readonly ctrl: boolean;
  readonly alt: boolean;
  readonly shift: boolean;
  readonly meta: boolean;
}

/** A `ceyx.error`. */
export interface HostError {
  readonly contract: 'ceyx.error';
  readonly contract_version: string;
  readonly code: string;
  readonly class: string;
  readonly source: 'ceyx';
  readonly message: string;
  readonly request_id: string;
  readonly retry_after_seconds?: number;
  readonly location?: { readonly pointer: string };
  readonly findings?: readonly HostError[];
}

type Empty = Readonly<Record<string, never>>;

/** The body of each kind a host sends. */
export interface FromHost {
  readonly start: Start;
  readonly route: { readonly route: string };
  readonly theme: Pick<Start, 'theme' | 'density' | 'tokens'>;
  readonly shown: Empty;
  readonly hidden: Empty;
  readonly leaving: Empty;
  readonly answer: {
    readonly status?: number;
    readonly content_type?: string;
    readonly body?: string;
    readonly confirmed?: boolean;
  };
  readonly part: { readonly body: string };
  readonly end: Empty;
  readonly failed: { readonly error: HostError };
}

/** The body of each kind a piece sends. */
export interface FromPiece {
  readonly ready: Empty;
  readonly route: { readonly route: string };
  readonly title: { readonly title: string };
  readonly request: Ask;
  readonly cancel: Empty;
  readonly open: { readonly reference: string };
  readonly notice: { readonly level: Level; readonly text: string };
  readonly confirm: Question;
  readonly size: { readonly height: number };
  readonly key: Key;
  readonly leaving: { readonly unsaved?: boolean };
}

/** A message, by its kind. */
export type Message<Bodies> = {
  readonly [Kind in keyof Bodies]: {
    readonly id: string;
    readonly kind: Kind;
    readonly body: Bodies[Kind];
    readonly reply_to?: string;
  };
}[keyof Bodies];

/** The most bytes of a message, counted as its JSON text (MG-REQ-1456.4). */
export const MESSAGE_LIMIT = 256 * 1024;
/** The most requests a piece has open, its stream counted. */
export const OPEN_LIMIT = 8;
const DEPTH_LIMIT = 8;

/** The size of `value` as JSON text, in bytes; one that is no JSON has none. */
export function size(value: unknown): number | undefined {
  try {
    const text = JSON.stringify(value) as string | undefined;
    return text === undefined ? undefined : new TextEncoder().encode(text).length;
  } catch {
    return undefined;
  }
}

function deeper(value: unknown, depth: number): boolean {
  if (typeof value !== 'object' || value === null) return false;
  return depth === 0 || Object.values(value).some((part) => deeper(part, depth - 1));
}

/** What is wrong in `value` as a message, in either direction. */
export function checkMessage(value: unknown): Finding[] {
  if (message(value)) {
    return deeper(value, DEPTH_LIMIT) ? [{ code: 'CYX_CON_LIMIT', pointer: '' }] : [];
  }
  return findings(message.errors ?? []);
}

/** Whether `value` is a `ceyx.search_entry`. */
export const isEntry = (value: unknown): value is SearchEntry => entry(value);

export interface SearchEntry {
  readonly contract: 'ceyx.search_entry';
  readonly contract_version: string;
  readonly reference: string;
  readonly title: string;
  readonly kind: string;
  readonly summary?: string;
  readonly module: string;
}

/** Writes a message. */
export function write<Bodies>(
  id: string,
  kind: keyof Bodies,
  body: Bodies[keyof Bodies],
  replyTo?: string,
): object {
  const reply = replyTo === undefined ? {} : { reply_to: replyTo };
  return { contract: 'ceyx.ui_message', contract_version: '1.0.0', id, kind, body, ...reply };
}
