// What the catalog's search understood of the words typed: the kind, the loader, the game
// version and the words themselves, each with the piece of the text it was read from. The
// catalog service reads the text and the launcher and the site show the pieces, each with
// a cross that takes it back.

export const UNDERSTOOD_WHAT = ['kind', 'loader', 'game', 'word'] as const;
export type UnderstoodWhat = (typeof UNDERSTOOD_WHAT)[number];

export interface UnderstoodPart {
  what: UnderstoodWhat;
  /** The kind, the loader, the game version, or the idea a word stands for ("" for a name). */
  id: string;
  text: string;
  /** The piece of the typed text it was read from. */
  typed: string;
  /** Left out, because nothing had it together with the rest. */
  out: boolean;
}

export interface Understood {
  parts: UnderstoodPart[];
  /** Nothing had all the words: these have some of them. */
  any: boolean;
}

/** What makes the piece a part of a longer word or version ("26.1" of "26.1.2"). */
const GOES_ON = /^(?:[\p{L}\p{N}\p{M}]|[.-][\p{L}\p{N}])/u;
const WENT_ON = /(?:[\p{L}\p{N}\p{M}]|[\p{L}\p{N}][.-])$/u;

/** The text without one piece of it. The piece is taken where it stands as a word of its
 * own; where the language puts no spaces between words, its first place. */
export function withoutPart(text: string, typed: string): string {
  const piece = typed.trim();
  if (!piece) return text.trim();
  let at = -1;
  for (let i = text.indexOf(piece); i >= 0; i = text.indexOf(piece, i + 1)) {
    if (at < 0) at = i;
    if (!WENT_ON.test(text.slice(0, i)) && !GOES_ON.test(text.slice(i + piece.length))) {
      at = i;
      break;
    }
  }
  if (at < 0) return text.trim();
  return `${text.slice(0, at)} ${text.slice(at + piece.length)}`.replace(/\s+/gu, ' ').trim();
}
