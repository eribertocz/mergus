interface Check {
  (value: unknown): boolean;
  errors?: unknown;
}
export const message: Check;
