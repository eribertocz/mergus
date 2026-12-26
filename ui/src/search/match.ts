/** How the search compares what a person writes with a name (MG-REQ-1442.3). */

/** The least letters of a word in which one typing error is forgiven. */
const FORGIVEN = 5;

/** A text without case or accents. An "n" with a tilde is a letter of its own, not an "n". */
export const plain = (text: string): string =>
  text
    .normalize('NFKC')
    .toLowerCase()
    .replaceAll('\u00f1', '\u0001')
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .replaceAll('\u0001', '\u00f1');

/** The words of a plain text. */
export const words = (text: string): string[] => text.split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/** Whether `word` starts with `asked` with one letter more, less, changed or swapped. */
export function near(asked: string, word: string): boolean {
  let same = 0;
  while (same < asked.length && asked[same] === word[same]) same += 1;
  const starts = (from: number, at: number): boolean => word.startsWith(asked.slice(from), at);
  return (
    starts(same + 1, same + 1) ||
    starts(same + 1, same) ||
    starts(same, same + 1) ||
    (asked[same] === word[same + 1] && asked[same + 1] === word[same] && starts(same + 2, same + 2))
  );
}

/** A name, ready to be compared. */
export interface Name {
  readonly plain: string;
  readonly words: readonly string[];
}

export function name(text: string): Name {
  const small = plain(text);
  return { plain: small, words: words(small) };
}

/**
 * How well `found` answers `asked`: 0 is the whole name, 1 its start, 2 a part of it, 3 with a
 * typing error; `undefined` does not answer.
 */
export function rank(asked: Name, found: Name): number | undefined {
  if (asked.words.length === 0) return undefined;
  if (found.plain === asked.plain) return 0;
  if (found.plain.startsWith(asked.plain)) return 1;
  let forgiven = false;
  for (const word of asked.words) {
    if (found.plain.includes(word)) continue;
    if (word.length < FORGIVEN || !found.words.some((one) => near(word, one))) return undefined;
    forgiven = true;
  }
  return forgiven ? 3 : 2;
}
