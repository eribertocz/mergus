/** Every text of the UI, from the message files of `locales/` (MG-REQ-1318). */
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import english from '../../../locales/en/ui/components.ftl?raw';
import spanish from '../../../locales/es/ui/components.ftl?raw';

export type Language = 'en' | 'es';
export const LANGUAGES: readonly Language[] = ['en', 'es'];

function bundle(name: Language, source: string): FluentBundle {
  // Without the marks that isolate a variable: the pages put no right-to-left text in a message.
  const made = new FluentBundle(name, { useIsolating: false });
  made.addResource(new FluentResource(source));
  return made;
}

const bundles: Readonly<Record<Language, FluentBundle>> = {
  en: bundle('en', english),
  es: bundle('es', spanish),
};

let current: Language = 'en';
const changes = new EventTarget();

/** The language in use. */
export const language = (): Language => current;

/** Changes the language, and tells the components on the page. */
export function setLanguage(next: Language): void {
  current = next;
  changes.dispatchEvent(new Event('change'));
}

/** Calls `listener` at each change of language, until what it returns is called. */
export function onLanguage(listener: () => void): () => void {
  changes.addEventListener('change', listener);
  return () => {
    changes.removeEventListener('change', listener);
  };
}

/** The message `key` in the language in use. A key that is missing is shown as it is. */
export function text(key: string, variables?: Record<string, FluentVariable>): string {
  const message = bundles[current].getMessage(key);
  if (message?.value == null) return key;
  return bundles[current].formatPattern(message.value, variables);
}
