import type { DuplicatePreview } from '../../lib/contracts';
import { strings } from '../../lib/strings';

/** The longest name an installation takes (the core checks it too). */
export const NAME_MAX_LENGTH = 64;

/** "Survival (duplicate)", cut so it still fits a name. */
export function duplicateName(name: string): string {
  return fitName(strings.duplicateInstance.defaultName({ name }), name);
}

/** The characters of `text` as the core counts them: an emoji is one, never two halves. */
const chars = (text: string): string[] => Array.from(text);

/**
 * `full` made from `name` and more words, with `name` cut so all of it fits in
 * `max` characters. A cut never splits a character in two.
 */
export function fitName(full: string, name: string, max = NAME_MAX_LENGTH): string {
  if (chars(full).length <= max) return full;
  const at = full.indexOf(name);
  const before = at < 0 ? '' : full.slice(0, at);
  const after = at < 0 ? '' : full.slice(at + name.length);
  const room = Math.max(1, max - chars(before).length - chars(after).length);
  const cut = chars(name).slice(0, room).join('').trimEnd();
  return chars(`${before}${cut}${after}`).slice(0, max).join('');
}

/**
 * A date as part of a name, in `locale`, without the direction marks some
 * languages put around its parts (a right-to-left mark): the core takes
 * no name that holds one.
 */
export function dateForName(at: string | number, locale: string): string {
  return new Date(at)
    .toLocaleDateString(locale)
    .replace(/[\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '');
}

/** What the duplicate takes with the parts ticked. */
export function duplicateBytes(
  preview: DuplicatePreview,
  worlds: boolean,
  screenshots: boolean,
): number {
  return (
    preview.otherBytes +
    (worlds ? preview.worldBytes : 0) +
    (screenshots ? preview.screenshotBytes : 0)
  );
}
