import { useCallback, useEffect, useState } from 'react';
import type { IconName } from '../../../components/Icon';
import type { ModsMood, ModsMoods } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { textOf } from '../../mods/collections';
import type { InstallIconKey } from '../icons/art';

/** What was read this run, by game version ('' the default): the page comes back at
 * once when opened again, while it asks anew. */
const read = new Map<string, ModsMoods>();

/** Forgets what was read (tests start afresh). */
export function forgetMoods() {
  read.clear();
}

/**
 * The moods and blocks for a game version, its first one when null. While another
 * version is read, what was shown stays (`pending`), so the page keeps its place.
 */
export function useMoods(game: string | null) {
  const key = game ?? '';
  const [answer, setAnswer] = useState<{ key: string; data: ModsMoods } | null>(() => {
    const kept = read.get(key);
    return kept === undefined ? null : { key, data: kept };
  });
  const [failure, setFailure] = useState<{ key: string; attempt: number; text: string } | null>(
    null,
  );
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    ipc
      .modsMoods(key === '' ? null : key)
      .then((data) => {
        read.set(key, data);
        read.set(data.game, data);
        if (live) setAnswer({ key, data });
      })
      .catch((e: unknown) => {
        if (live) setFailure({ key, attempt, text: describeIpcError(e) });
      });
    return () => {
      live = false;
    };
  }, [key, attempt]);
  const retry = useCallback(() => {
    setAttempt((n) => n + 1);
  }, []);
  const kept = read.get(key);
  const data = kept ?? answer?.data ?? null;
  const error =
    failure !== null && failure.key === key && failure.attempt === attempt ? failure.text : null;
  return { data, pending: kept === undefined && error === null, error, retry };
}

/** A mood's or block's title in the interface language. */
export function titleOf(item: { key: string; titles: ModsMood['titles'] }): string {
  return textOf(item.titles) ?? item.key;
}

/** A mood's or block's note in the interface language. */
export function noteOf(item: { notes: ModsMood['notes'] }): string {
  return textOf(item.notes) ?? '';
}

/** The launcher's icons a mood may name (`icon` in the catalog's moods). */
const MOOD_ICONS: ReadonlySet<string> = new Set([
  'armchair',
  'compass',
  'wand',
  'gear',
  'house',
  'flame',
  'star',
  'sword',
  'castle',
  'mountains',
  'paw',
  'chest',
  'heart',
  'sparkles',
  'cube',
  'books',
  'island',
  'tent',
  'apple',
  'feather',
  'ghost',
  'boxes',
  'bulb',
] satisfies IconName[]);

/** A mood's icon, or the star when it names none of those. */
export function moodIcon(mood: Pick<ModsMood, 'icon'>): IconName {
  return MOOD_ICONS.has(mood.icon) ? (mood.icon as IconName) : 'star';
}

/** The new installation's pixel picture for a mood; null leaves the launcher's own. */
const PICTURES: Partial<Record<string, InstallIconKey>> = {
  comfy: 'bed',
  adventure: 'pack_exploration',
  magic: 'pack_magic',
  tech: 'pack_tech',
  building: 'pack_building',
  harder: 'pack_hardcore',
};

export function moodPicture(mood: string | null): InstallIconKey | null {
  return mood === null ? null : (PICTURES[mood] ?? null);
}

/** "Adventures 1.21.1": the name an installation by mood gets when none is typed. */
export function defaultMoodName(mood: ModsMood | null, game: string): string {
  return mood === null ? game : strings.instances.moods.defaultName({ mood: titleOf(mood), game });
}
