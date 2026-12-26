// The checks of the schemas of Ceyx (MG-REQ-1441.3). Ajv writes them as code while the UI is
// built, because the policy of the pages forbids code made in the browser.
import { readdirSync, readFileSync } from 'node:fs';
import { Ajv2020, type ValidateFunction } from 'ajv/dist/2020.js';
import standalone from 'ajv/dist/standalone/index.js';
import type { Plugin } from 'vite';
import { type Fault, type Finding, findings } from '../src/messages/findings.ts';

const FOLDER = new URL('../contracts/ceyx/schemas/', import.meta.url);
const id = (name: string): string => `https://ceyx.invalid/contracts/${name}.schema.json`;

function schemas(verbose: boolean): Ajv2020 {
  // The schemas are the text of Ceyx: what Ajv would write in another way is not a fault.
  const ajv = new Ajv2020({ strict: false, verbose, code: { source: true, esm: true } });
  for (const file of readdirSync(FOLDER)) {
    ajv.addSchema(JSON.parse(readFileSync(new URL(file, FOLDER), 'utf8')) as object);
  }
  return ajv;
}

let ready: Ajv2020 | undefined;

/** What is wrong in `value`, a document of the contract `name`, such as `ceyx.ui_manifest`. */
export function check(name: string, value: unknown): Finding[] {
  ready ??= schemas(true);
  const validate = ready.getSchema(id(name)) as ValidateFunction | undefined;
  if (validate === undefined) throw new Error(`there is no schema of ${name}`);
  if (validate(value)) return [];
  return findings((validate.errors ?? []) as Fault[]);
}

/** The checks of what crosses the channel of a piece, as the code of a module. */
export function code(): string {
  const written = standalone(schemas(false), {
    message: id('ceyx.ui_message'),
    entry: id('ceyx.search_entry'),
  });
  // The one thing the code of Ajv asks of a library: the length of a text in characters.
  const length = '((text) => [...text].length)';
  const own = written.replaceAll('require("ajv/dist/runtime/ucs2length").default', length);
  if (own.includes('require(')) throw new Error('the checks ask for a library');
  return own;
}

/** The module `virtual:ceyx-checks`, which is `code`. */
export function checks(): Plugin {
  const name = 'virtual:ceyx-checks';
  return {
    name: 'mergus-ceyx-checks',
    resolveId: (source) => (source === name ? `\0${name}` : undefined),
    load: (source) => (source === `\0${name}` ? code() : undefined),
  };
}
