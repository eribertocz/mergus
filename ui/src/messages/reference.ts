/** The stable references of the platform (MG-REQ-1441.4): `ornis:<module>/<kind>/<id>`. */

/** The kinds of the objects of Mergus. */
export const KINDS = [
  'source',
  'raw',
  'model',
  'gold',
  'column',
  'run',
  'incident',
  'environment',
] as const;
export type Kind = (typeof KINDS)[number];

export interface Reference {
  readonly module: string;
  readonly kind: string;
  readonly id: string;
  readonly version?: string;
}

const NAME = '[a-z][a-z0-9_]{0,31}';
const ID = '[A-Za-z0-9._~-]{1,128}';
const FORM = new RegExp(`^ornis:(${NAME})/(${NAME})/(${ID})(?:@(${ID}))?$`);

/** Reads a reference. Any other text, an address too, is none. */
export function parseReference(text: string): Reference | undefined {
  const [, module, kind, id, version] = FORM.exec(text) ?? [];
  if (module === undefined || kind === undefined || id === undefined || text.length > 320) {
    return undefined;
  }
  return { module, kind, id, ...(version === undefined ? {} : { version }) };
}

const hexadecimal = (byte: number): string => byte.toString(16).padStart(2, '0');
const encoder = new TextEncoder();

/** The `id` of an object whose identity is its name. */
export async function idOfName(name: string): Promise<string> {
  const bytes = encoder.encode(name);
  const dots = name === '.' || name === '..';
  const id = [...bytes]
    .map((byte) => {
      const letter = String.fromCharCode(byte);
      const plain = byte < 128 && /[A-Za-z0-9._-]/.test(letter) && !dots;
      return plain ? letter : `~${hexadecimal(byte).toUpperCase()}`;
    })
    .join('');
  if (id.length <= 128) return id;
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return `~sha256-${[...hash].map(hexadecimal).join('')}`;
}

/** The reference of an object of Mergus. */
export const reference = (kind: Kind, id: string): string => `ornis:mergus/${kind}/${id}`;
