import type { ModsChange, ModsChanges } from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { strings } from '../../lib/strings';

/** Projects named per group in a version's notes, which the catalog bounds in size. */
const NOTE_NAMES = 20;

/**
 * The changes as plain lines for a new version's notes: another
 * Minecraft version or loader, then the added, updated and removed projects
 * by name (the first 20 of each, so the notes stay within the catalog's
 * size), with "and N more" past them.
 */
export function changesText(changes: ModsChanges): string {
  const t = strings.mods.changes;
  const names = (list: ModsChange[], count: number) => {
    const named = list.slice(0, NOTE_NAMES);
    const shown = named.map((change) => {
      const title = change.title === '' ? t.unnamed : change.title;
      const moved =
        change.from !== null && change.to !== null
          ? `${change.from} → ${change.to}`
          : (change.to ?? '');
      return moved === '' ? title : `${title} ${moved}`;
    });
    if (count > named.length) {
      shown.push(strings.mods.project.andMore({ count: count - named.length }));
    }
    return shown.join(', ');
  };
  return [
    changes.game === null
      ? null
      : `${t.game} ${gameVersionName(changes.game.from)} → ${gameVersionName(changes.game.to)}`,
    changes.loader === null ? null : `${t.loader} ${changes.loader.from} → ${changes.loader.to}`,
    changes.addedCount > 0 ? `${t.addedTitle}: ${names(changes.added, changes.addedCount)}` : null,
    changes.updatedCount > 0
      ? `${t.updatedTitle}: ${names(changes.updated, changes.updatedCount)}`
      : null,
    changes.removedCount > 0
      ? `${t.removedTitle}: ${names(changes.removed, changes.removedCount)}`
      : null,
  ]
    .filter((line) => line !== null)
    .join('\n');
}
