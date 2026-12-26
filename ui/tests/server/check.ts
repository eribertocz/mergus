import { check } from '../../scripts/checks.ts';

/** Whether `value` is a `ceyx.search_entry`. */
export const isEntry = (value: unknown): boolean => check('ceyx.search_entry', value).length === 0;
