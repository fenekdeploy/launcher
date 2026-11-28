// A query typed with the other keyboard layout on: "sodium" typed in the second layout, or
// a word of the second language typed in the US layout. Only these two layouts: the keys the
// launcher's players mostly switch between.

const LATIN = "`qwertyuiop[]asdfghjkl;'zxcvbnm,.";
const CYRILLIC = 'ёйцукенгшщзхъфывапролджэячсмитьбю';

const TO_CYRILLIC = new Map<string, string>();
const TO_LATIN = new Map<string, string>();
Array.from(LATIN).forEach((key, index) => {
  const letter = CYRILLIC[index];
  if (letter === undefined) return;
  TO_CYRILLIC.set(key, letter);
  TO_LATIN.set(letter, key);
});

const HAS_CYRILLIC = /[а-яё]/iu;
const HAS_LATIN = /[a-z]/iu;

function swap(text: string, keys: ReadonlyMap<string, string>): string {
  return Array.from(text, (char) => {
    const lower = char.toLowerCase();
    const other = keys.get(lower);
    if (other === undefined) return char;
    return char === lower ? other : other.toUpperCase();
  }).join('');
}

/**
 * `text` as the same keys give it in the other layout, or null when it holds letters of
 * both (or neither) or nothing changes.
 */
export function otherLayout(text: string): string | null {
  const cyrillic = HAS_CYRILLIC.test(text);
  const latin = HAS_LATIN.test(text);
  if (cyrillic === latin) return null;
  const swapped = swap(text, cyrillic ? TO_LATIN : TO_CYRILLIC);
  return swapped === text ? null : swapped;
}
