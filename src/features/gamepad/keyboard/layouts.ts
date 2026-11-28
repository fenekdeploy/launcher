// The launcher's own keyboard for a gamepad (stage 7): the letters of the
// interface's language and Latin ones (nicks and addresses are Latin), drawn where a
// computer's keyboard has them, and a page of digits and signs.

/** A set of keys: rows of what each key types. */
export type KeyRows = readonly (readonly string[])[];

export interface KeyLayout {
  /** The language whose letters these are, as the interface names languages. */
  readonly tag: string;
  /** What the language key shows for these letters. */
  readonly mark: string;
  readonly rows: KeyRows;
}

const DIGITS = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];

export const LATIN: KeyLayout = {
  tag: 'en',
  mark: 'EN',
  rows: [
    DIGITS,
    ['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p'],
    ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', '_'],
    ['z', 'x', 'c', 'v', 'b', 'n', 'm', '.', '-', '@'],
  ],
};

const CYRILLIC: KeyLayout = {
  tag: 'ru',
  mark: 'RU',
  rows: [
    DIGITS,
    ['й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з', 'х', 'ъ'],
    ['ф', 'ы', 'в', 'а', 'п', 'р', 'о', 'л', 'д', 'ж', 'э', 'ё'],
    ['я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю', '.', ',', '-'],
  ],
};

const ARABIC: KeyLayout = {
  tag: 'ar',
  mark: 'ع',
  rows: [
    ['١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩', '٠'],
    ['ض', 'ص', 'ث', 'ق', 'ف', 'غ', 'ع', 'ه', 'خ', 'ح', 'ج', 'د'],
    ['ش', 'س', 'ي', 'ب', 'ل', 'ا', 'ت', 'ن', 'م', 'ك', 'ط', 'ذ'],
    ['ئ', 'ء', 'ؤ', 'ر', 'لا', 'ى', 'ة', 'و', 'ز', 'ظ', '،', '.'],
  ],
};

/** The page of digits and signs, the same in every language. */
export const SIGNS: KeyRows = [
  DIGITS,
  ['@', '#', '$', '%', '&', '*', '(', ')', '_', '+'],
  ['-', '=', '/', '\\', ':', ';', '"', "'", '!', '?'],
  [',', '.', '<', '>', '[', ']', '{', '}', '~', '|'],
];

const OWN: readonly KeyLayout[] = [CYRILLIC, ARABIC];

/**
 * The letters the keyboard offers for an interface language, its own first: Latin
 * alone where the language has none of its own here.
 */
export function layoutsFor(language: string): KeyLayout[] {
  const base = language.split('-')[0] ?? language;
  const own = OWN.find((layout) => layout.tag === base);
  return own === undefined ? [LATIN] : [own, LATIN];
}

/** A key's text with Shift: a letter's capital, anything else as it is. */
export function shifted(key: string, shift: boolean): string {
  return shift ? key.toLocaleUpperCase() : key;
}

/** What a field holds after typing `text` over its selection, and where the caret goes. */
export function typed(
  value: string,
  start: number | null,
  end: number | null,
  text: string,
  maxLength: number,
): { value: string; caret: number } {
  const from = clamp(start ?? value.length, value.length);
  const to = Math.max(from, clamp(end ?? from, value.length));
  let insert = text;
  if (maxLength >= 0) {
    const room = maxLength - (value.length - (to - from));
    // Whole characters only: a pair of surrogates is never cut.
    insert = Array.from(insert).slice(0, Math.max(0, room)).join('');
  }
  return { value: value.slice(0, from) + insert + value.slice(to), caret: from + insert.length };
}

/** What a field holds after Backspace, and where the caret goes. */
export function erased(
  value: string,
  start: number | null,
  end: number | null,
): { value: string; caret: number } {
  const from = clamp(start ?? value.length, value.length);
  const to = Math.max(from, clamp(end ?? from, value.length));
  if (from !== to) return { value: value.slice(0, from) + value.slice(to), caret: from };
  if (from === 0) return { value, caret: 0 };
  // The whole character before the caret, a surrogate pair included.
  const before = Array.from(value.slice(0, from));
  before.pop();
  const head = before.join('');
  return { value: head + value.slice(from), caret: head.length };
}

function clamp(at: number, length: number): number {
  return Math.min(Math.max(0, at), length);
}
