/** What a piece reads from Mergus, and the errors it gets (MG-REQ-1433). */
import type { Ask } from '../messages/messages';
import { text } from '../text/messages';
import { type Host, Refused } from './host';

/** An error in its three parts: what happened, what to do and where (MG-REQ-1433.3). */
export interface Problem {
  readonly message: string;
  readonly hint: string;
  /** The code and, when it is known, the place. */
  readonly where: string;
}

/** An answer of Mergus that is an error. */
export class Failed extends Error {
  readonly problem: Problem;
  readonly status: number;

  constructor(problem: Problem, status: number) {
    super(problem.message);
    this.problem = problem;
    this.status = status;
  }
}

const words = (value: unknown): string => (typeof value === 'string' ? value : '');

/** Where an error is: a text, or a file with its line. */
function place(value: unknown): string {
  if (typeof value !== 'object' || value === null) return words(value);
  const { file, path, line } = value as Record<string, unknown>;
  const name = words(file) || words(path);
  return typeof line === 'number' ? `${name}:${line}` : name;
}

function problem(body: string, status: number): Problem {
  let told: Record<string, unknown> = {};
  try {
    told = JSON.parse(body) as Record<string, unknown>;
  } catch {
    // An answer that is not of Mergus: its number says all that is known.
  }
  return {
    message: words(told['message']) || words(told['title']) || text('error-unknown'),
    hint: words(told['hint']) || text('error-unknown-more'),
    where: [words(told['code']) || String(status), place(told['location'])]
      .filter((part) => part !== '')
      .join(' · '),
  };
}

/** What to tell of `error`, whatever failed. */
export function problemOf(error: unknown): Problem {
  if (error instanceof Failed) return error.problem;
  if (error instanceof Refused) {
    const passes = error.passes;
    return {
      message: text(passes ? 'error-unreached' : 'error-unknown'),
      hint: text(passes ? 'error-unreached-more' : 'error-unknown-more'),
      where: error.error.code,
    };
  }
  throw error;
}

async function send<T>(host: Host, ask: Ask, signal?: AbortSignal): Promise<T> {
  const { status = 0, body = '' } = await host.request(ask, undefined, signal);
  if (status < 200 || status > 299) throw new Failed(problem(body, status), status);
  return (body === '' ? undefined : JSON.parse(body)) as T;
}

const query = (values: Readonly<Record<string, string>>) =>
  Object.entries(values)
    .filter(([, value]) => value !== '')
    .map(([name, value]) => ({ name, value }));

/** Reads the document at `path`. */
export const read = <T>(
  host: Host,
  path: string,
  values: Readonly<Record<string, string>> = {},
  signal?: AbortSignal,
): Promise<T> => send(host, { method: 'GET', path, query: query(values) }, signal);

/** Sends `body` to `path`, which changes something. */
export const change = <T>(
  host: Host,
  method: Exclude<Ask['method'], 'GET'>,
  path: string,
  body: unknown,
): Promise<T> =>
  send(host, { method, path, content_type: 'application/json', body: JSON.stringify(body) });
