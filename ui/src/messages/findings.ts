/** What is wrong in a document of Ceyx, as its test kit names it (CON-1.19). */

/** The place of a fault in a document, as a JSON pointer, and its code. */
export interface Finding {
  readonly code:
    | 'CYX_CON_FIELD_MISSING'
    | 'CYX_CON_UNKNOWN_FIELD'
    | 'CYX_CON_LIMIT'
    | 'CYX_CON_NUMBER_INVALID'
    | 'CYX_CON_VALUE_INVALID';
  readonly pointer: string;
}

/** What Ajv says of one fault. */
export interface Fault {
  readonly keyword: string;
  readonly instancePath: string;
  readonly params: Readonly<Record<string, unknown>>;
  /** The rule that refused it, when Ajv is asked for it. */
  readonly schema?: unknown;
}

const LIMITS = ['maxLength', 'maxItems', 'maximum', 'minimum'];
/** They only say that a fault is in one of their parts, which is another fault of the list. */
const GROUPS = ['if', 'allOf', 'oneOf', 'anyOf', '$ref'];

const escaped = (name: unknown): string => String(name).replaceAll('~', '~0').replaceAll('/', '~1');

/**
 * The findings of `faults`. A document that has a field its other fields refuse gives the fault
 * `not`, whose field only its rule names.
 */
export function findings(faults: readonly Fault[]): Finding[] {
  return faults
    .filter(({ keyword }) => !GROUPS.includes(keyword))
    .map(({ keyword, instancePath, params, schema }) => {
      const at = (name: unknown): string => `${instancePath}/${escaped(name)}`;
      if (keyword === 'required' || keyword === 'dependentRequired') {
        return { code: 'CYX_CON_FIELD_MISSING', pointer: at(params['missingProperty']) };
      }
      if (keyword === 'additionalProperties') {
        return { code: 'CYX_CON_UNKNOWN_FIELD', pointer: at(params['additionalProperty']) };
      }
      const pointer = instancePath;
      if (keyword === 'maximum' && params['limit'] === Number.MAX_SAFE_INTEGER) {
        return { code: 'CYX_CON_NUMBER_INVALID', pointer };
      }
      if (LIMITS.includes(keyword)) return { code: 'CYX_CON_LIMIT', pointer };
      if (keyword === 'type' && params['type'] === 'integer') {
        return { code: 'CYX_CON_NUMBER_INVALID', pointer };
      }
      const refused =
        keyword === 'not' ? (schema as { required?: string[] } | undefined) : undefined;
      const field = refused?.required?.[0];
      return {
        code: 'CYX_CON_VALUE_INVALID',
        pointer: field === undefined ? pointer : at(field),
      };
    });
}
