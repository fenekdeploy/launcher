import type { DuplicatePreview } from '../../lib/contracts';
import { strings } from '../../lib/strings';

/** The longest name an installation takes (the core checks it too). */
export const NAME_MAX_LENGTH = 64;

/** "Survival (duplicate)", cut so it still fits a name. */
export function duplicateName(name: string): string {
  return fitName(strings.duplicateInstance.defaultName({ name }), name);
}

/** `full` made from `name` and more words, with `name` cut so all of it fits. */
export function fitName(full: string, name: string): string {
  if (full.length <= NAME_MAX_LENGTH) return full;
  const at = full.indexOf(name);
  const before = at < 0 ? '' : full.slice(0, at);
  const after = at < 0 ? '' : full.slice(at + name.length);
  const room = Math.max(1, NAME_MAX_LENGTH - before.length - after.length);
  return `${before}${name.slice(0, room).trimEnd()}${after}`.slice(0, NAME_MAX_LENGTH);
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
