/** The checks of the schemas of Ceyx, which the build writes as code (`scripts/checks.ts`). */
declare module 'virtual:ceyx-checks' {
  interface Check {
    (value: unknown): boolean;
    errors?: readonly import('./findings').Fault[] | null;
  }
  export const message: Check;
  export const entry: Check;
}
