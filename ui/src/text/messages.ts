/** Every text of the UI, from the message files of `locales/` (MG-REQ-1318). */
import { FluentBundle, FluentResource, type FluentVariable } from '@fluent/bundle';
import english from '../../../locales/en/ui/components.ftl?raw';
import frameEnglish from '../../../locales/en/ui/frame.ftl?raw';
import spanish from '../../../locales/es/ui/components.ftl?raw';
import frameSpanish from '../../../locales/es/ui/frame.ftl?raw';

export type Language = 'en' | 'es';
export const LANGUAGES: readonly Language[] = ['en', 'es'];

// Without the marks that isolate a variable: the pages put no right-to-left text in a message.
const bundles: Readonly<Record<Language, FluentBundle>> = {
  en: new FluentBundle('en', { useIsolating: false }),
  es: new FluentBundle('es', { useIsolating: false }),
};

/** Adds the messages of a section, from its file of each language. */
export function addTexts(sources: Readonly<Record<Language, string>>): void {
  for (const name of LANGUAGES) bundles[name].addResource(new FluentResource(sources[name]));
}

addTexts({ en: english, es: spanish });
addTexts({ en: frameEnglish, es: frameSpanish });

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
