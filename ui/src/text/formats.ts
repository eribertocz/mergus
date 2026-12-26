/** Times as the person reads them (MG-REQ-1442.5): in the time zone of the project. */
import { language } from './messages';

interface Formats {
  /** The locale of numbers and dates; empty is the language in use. */
  readonly locale: string;
  readonly zone: string;
}

let current: Formats = { locale: '', zone: 'UTC' };

/** Sets the locale the host gives, or the time zone the project has. */
export function setFormats(formats: Partial<Formats>): void {
  current = { ...current, ...formats };
}

const locale = (): string => (current.locale === '' ? language() : current.locale);

const year = (time: Date): string =>
  new Intl.DateTimeFormat('en', { year: 'numeric', timeZone: current.zone }).format(time);

/** The day and the hour of `time` in the project. The year is there when it is not this one. */
export const moment = (time: Date, now = new Date()): string =>
  new Intl.DateTimeFormat(locale(), {
    ...(year(time) === year(now) ? {} : { year: 'numeric' }),
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
    timeZone: current.zone,
  }).format(time);

/** The hour of `time` in the project. */
export const clock = (time: Date): string =>
  new Intl.DateTimeFormat(locale(), { timeStyle: 'short', timeZone: current.zone }).format(time);

/** `time` in UTC, as files and logs write it. */
export const universal = (time: Date): string =>
  `${time.toISOString().slice(0, 16).replace('T', ' ')} UTC`;

const UNITS = [
  ['year', 365 * 24 * 3600],
  ['month', 30 * 24 * 3600],
  ['day', 24 * 3600],
  ['hour', 3600],
  ['minute', 60],
] as const;

/** How far `time` is from `now`, such as "3 hours ago". */
export function relative(time: Date, now = new Date()): string {
  const seconds = (time.getTime() - now.getTime()) / 1000;
  const format = new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' });
  for (const [unit, length] of UNITS) {
    const count = Math.trunc(seconds / length);
    if (count !== 0) return format.format(count, unit);
  }
  return format.format(0, 'second');
}
