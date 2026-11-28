import { isolate } from '../../lib/strings';

/** Names other players chose are cut to this many characters on a card. */
const NAME_MAX = 64;

/**
 * A name another player wrote (a world, a game), as a card shows it: without line
 * breaks, controls and direction marks, at most 64 characters, isolated for RTL.
 */
export function plain(text: string): string {
  const kept = Array.from(text)
    .filter((c) => {
      const code = c.codePointAt(0) ?? 0;
      return !(
        code < 0x20 ||
        (code >= 0x7f && code <= 0x9f) ||
        code === 0x200e ||
        code === 0x200f ||
        code === 0x061c ||
        (code >= 0x202a && code <= 0x202e) ||
        (code >= 0x2066 && code <= 0x2069)
      );
    })
    .slice(0, NAME_MAX)
    .join('')
    .trim();
  return isolate(kept);
}
