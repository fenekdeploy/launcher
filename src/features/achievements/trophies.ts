// Trophies: a simple achievement, the launcher's own or a game's or mod's
// advancement, gives a trophy of a game's item, worn where its shape says. Items that
// make no sense to wear as they are (a sword, a bucket, a bed) have shapes of their own
// from the skins catalog (a hunter's star, a mini bucket, a moon pin); a tool is carried
// on the back; anything else hangs on a hip: a block as a small cube on a chain, the
// rest as a keychain charm. The mod builds the back and hip ones from the game's own
// pictures the same way (`Trophies.java`).
import { useEffect, useMemo, useState } from 'react';
import type {
  AchievementsView,
  AdvancementItem,
  DecorCatalog,
  Trophy,
  TrophyPlace,
} from '../../lib/contracts';
import { MAX_TROPHIES } from '../../lib/contracts';
import type { StageDecor } from '../skins/decor3d';
import { stageDecorOf, useDecorCatalog } from '../skins/decorData';
import { iconPixels, medalPixels, trophyModel, trophyPicture, trophyTexture } from './trophyBuild';
import { ownModelAt, trophyShape } from './trophyShape';

export {
  iconPixels,
  medalPixels,
  trophyModel,
  trophyPicture,
  trophyTexture,
  type Pixels,
} from './trophyBuild';
export { formOf, ownModelAt, trophyShape, type TrophyShape } from './trophyShape';
import { parseDecorModel } from '../skins/decorModel';
import { ipc } from '../../lib/ipc';
import { language } from '../../lib/strings';
import { drawsOwn } from './icons';
import { learnSent } from './sent';
import { words } from './words';

const pictures = new Map<string, Promise<string>>();

/** Asks [`useIconPicture`] for the medal: an item whose icon is not known. */
export const MEDAL_ICON = 'medal';

/** A trophy's card picture for an icon (or the [`MEDAL_ICON`]); null while it comes or
 * without one. */
export function useIconPicture(icon: string | undefined): string | null {
  const [made, setMade] = useState<{ icon: string; src: string } | null>(null);
  useEffect(() => {
    if (icon === undefined) return;
    let live = true;
    let asked = pictures.get(icon);
    if (asked === undefined) {
      asked = (icon === MEDAL_ICON ? Promise.resolve(medalPixels()) : iconPixels(icon)).then(
        trophyPicture,
      );
      pictures.set(icon, asked);
      asked.catch(() => pictures.delete(icon));
    }
    asked
      .then((src) => {
        if (live) setMade({ icon, src });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [icon]);
  return made !== null && made.icon === icon ? made.src : null;
}

/** What the core drew of the trophies' items: icons, and a plain block's side and top. */
export interface TrophyLooks {
  icons: Readonly<Record<string, string>>;
  blocks: Readonly<Record<string, readonly [string, string]>>;
}

export const NO_LOOKS: TrophyLooks = { icons: {}, blocks: {} };

/** A built trophy (on the back or a hip) ready for the stage; an item whose icon is not
 * known wears the medal, as in the game. */
async function builtTrophy(t: Trophy, looks: TrophyLooks, key: string): Promise<StageDecor | null> {
  if (t.place !== 'back' && t.place !== 'hip_right' && t.place !== 'hip_left') return null;
  const faces = t.place === 'back' ? undefined : looks.blocks[t.item];
  const icon = looks.icons[t.item];
  const [p, top] =
    faces !== undefined
      ? await Promise.all([iconPixels(faces[0]), iconPixels(faces[1])])
      : [icon === undefined ? medalPixels() : await iconPixels(icon), null];
  const model = parseDecorModel(trophyModel(p, t.place, faces !== undefined));
  if (model === null) return null;
  return { key, model, frames: { key, frames: [trophyTexture(p, top)], durations: [1000] } };
}

/** Trophies ready for the stage, each in its shape; one that cannot be made is left out. */
export function useStageTrophies(
  trophies: readonly Trophy[],
  looks: TrophyLooks,
): readonly StageDecor[] {
  const catalog = useDecorCatalog(trophies.length > 0);
  const known = catalog === 'failed' ? null : catalog;
  const [made, setMade] = useState<readonly StageDecor[]>([]);
  // A built trophy's look (its icon or block faces) is part of its key: the medal shown
  // while the looks load is then replaced once they come.
  const lookOf = (item: string) =>
    `${looks.icons[item] ?? ''}:${looks.blocks[item]?.[0] ?? ''}:${looks.blocks[item]?.[1] ?? ''}`;
  const keys = trophies
    .map((t) => {
      const own = trophyShape(t.item, known).own;
      const look = own === null ? lookOf(t.item) : '';
      return `${t.place}:${t.item}:${own === null ? '' : ownModelAt(own, t.place)}:${look}`;
    })
    .join('|');
  useEffect(() => {
    let live = true;
    const make = async (t: Trophy): Promise<StageDecor | null> => {
      const own = trophyShape(t.item, known).own;
      const key = `trophy:${t.place}:${t.item}:${own?.id ?? lookOf(t.item)}`;
      try {
        return own === null
          ? await builtTrophy(t, looks, key)
          : await stageDecorOf(own, ownModelAt(own, t.place), null, key);
      } catch {
        return null;
      }
    };
    void Promise.all(trophies.map(make)).then((list) => {
      if (live) setMade(list.filter((d): d is StageDecor => d !== null));
    });
    return () => {
      live = false;
    };
    // `keys` names everything `trophies`, `looks` and the catalog hold that matters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keys]);
  return made;
}

/** One trophy the player has or can earn: what it is for, its item and its name. */
export interface TrophyEntry {
  of: string;
  item: string;
  /** Its achievement's or advancement's name; null for a secret one. */
  name: string | null;
  held: boolean;
}

/** Every trophy of the achievements screen: the launcher's simple ones, then each game's
 * and mod's advancement that opens no cosmetic of its own, held first. */
export function trophiesOf(
  view: AchievementsView,
  launcherName: (id: string) => string,
  rewarded: (id: string) => boolean,
): TrophyEntry[] {
  const out: TrophyEntry[] = [];
  for (const group of view.groups) {
    for (const item of group.items) {
      if (item.trophy === null) continue;
      out.push({
        of: item.id,
        item: item.trophy,
        name: launcherName(item.id),
        held: item.earnedAt !== null,
      });
    }
  }
  const advancement = (a: AdvancementItem) => {
    if (a.icon === null || rewarded(a.id)) return;
    out.push({ of: a.id, item: a.icon, name: a.title, held: a.done });
  };
  for (const tab of [...view.collection.game.tabs, ...view.collection.mods.tabs]) {
    tab.items.forEach(advancement);
  }
  return [...out.filter((t) => t.held), ...out.filter((t) => !t.held)];
}

/** The trophies worn after putting `entry`'s on where its shape sits (a hip: the right,
 * else the left, else instead of the hip one worn longest), instead of the one there,
 * and with the one worn longest taken off past [`MAX_TROPHIES`]; off when it was worn. */
export function toggleTrophy(
  worn: readonly Trophy[],
  entry: { of: string; item: string },
  catalog: DecorCatalog | null,
): Trophy[] {
  if (worn.some((t) => t.of === entry.of)) return worn.filter((t) => t.of !== entry.of);
  const at = trophyShape(entry.item, catalog).at;
  const hips = (['hip_right', 'hip_left'] as const).filter((p) => worn.every((t) => t.place !== p));
  const place: TrophyPlace =
    at !== 'hip'
      ? at
      : (hips[0] ??
        worn.find((t) => t.place === 'hip_right' || t.place === 'hip_left')?.place ??
        'hip_right');
  const kept = worn.filter((t) => t.place !== place);
  const room = kept.slice(Math.max(0, kept.length - (MAX_TROPHIES - 1)));
  return [...room, { of: entry.of, item: entry.item, place }];
}

/** Several trophies put on in turn, the last ones winning their places. */
export function wearTrophies(
  entries: readonly { of: string; item: string }[],
  catalog: DecorCatalog | null,
): Trophy[] {
  return entries.reduce<Trophy[]>((worn, e) => toggleTrophy(worn, e, catalog), []);
}

/** Whether two trophy lists hold the same trophies in the same places regardless of order. */
export function sameTrophies(a: readonly Trophy[], b: readonly Trophy[]): boolean {
  return (
    a.length === b.length && a.every((t) => b.some((w) => w.of === t.of && w.place === t.place))
  );
}

/** `tried` chosen without knowing which trophies the account wears: the worn ones stay
 * on every place the tried ones leave free, up to [`MAX_TROPHIES`]. */
export function withWornTrophies(tried: readonly Trophy[], worn: readonly Trophy[]): Trophy[] {
  const next = [...tried];
  for (const w of worn) {
    if (next.length >= MAX_TROPHIES) break;
    if (next.some((t) => t.of === w.of || t.place === w.place)) continue;
    next.push(w);
  }
  return next;
}

/** The worn trophies with those a locked try-on pushed off by the cap first: they come
 * back before one the player took off on their own. */
function pushedFirst(worn: readonly Trophy[], pushed: readonly string[]): Trophy[] {
  return [
    ...worn.filter((w) => pushed.includes(w.of)),
    ...worn.filter((w) => !pushed.includes(w.of)),
  ];
}

/** The worn trophies that putting `next` on in place of `before` pushed off by the cap
 * for a locked one (not the one on its own place). */
export function pushedByLocked(
  before: readonly Trophy[],
  next: readonly Trophy[],
  entries: readonly TrophyEntry[] | null,
): string[] {
  const locked = new Set(entries?.filter((e) => !e.held).map((e) => e.of) ?? []);
  const added = next.filter((n) => !before.some((t) => t.of === n.of));
  const lockedPlaces = new Set(added.filter((a) => locked.has(a.of)).map((a) => a.place));
  if (lockedPlaces.size === 0) return [];
  return before
    .filter((t) => !next.some((n) => n.of === t.of) && !lockedPlaces.has(t.place))
    .map((t) => t.of);
}

/** The trophies to send to the server when wearing `tried`: drops locked trial trophies
 * and restores any worn trophy displaced by a locked trial on the same place or by the
 * [`MAX_TROPHIES`] cap. */
export function wearableTrophiesOf(
  tried: readonly Trophy[],
  wornNow: readonly Trophy[],
  entries: readonly TrophyEntry[] | null,
  pushed: readonly string[] = [],
): Trophy[] {
  const worn = pushedFirst(wornNow, pushed);
  const locked = new Set(entries?.filter((e) => !e.held).map((e) => e.of) ?? []);
  const kept: Trophy[] = [];
  const usedPlaces = new Set<TrophyPlace>();
  const lockedPlaces = new Set<TrophyPlace>();
  let lockedCount = 0;
  for (const t of tried) {
    if (locked.has(t.of)) {
      lockedPlaces.add(t.place);
      lockedCount += 1;
      continue;
    }
    kept.push(t);
    usedPlaces.add(t.place);
  }
  let restored = 0;
  for (const w of worn) {
    if (kept.length >= MAX_TROPHIES) break;
    if (kept.some((t) => t.of === w.of)) continue;
    if (lockedPlaces.has(w.place) && !usedPlaces.has(w.place)) {
      kept.push(w);
      usedPlaces.add(w.place);
      restored += 1;
    }
  }
  if (tried.length >= MAX_TROPHIES && restored < lockedCount) {
    for (const w of worn) {
      if (kept.length >= MAX_TROPHIES || restored >= lockedCount) break;
      if (kept.some((t) => t.of === w.of) || usedPlaces.has(w.place)) continue;
      kept.push(w);
      usedPlaces.add(w.place);
      restored += 1;
    }
  }
  return kept;
}

/** Removes one trophy from `tried`, restoring any worn trophy displaced on its place or by
 * the [`MAX_TROPHIES`] cap; returns null when the remaining list matches `worn`. */
export function removeTriedTrophy(
  tried: readonly Trophy[],
  removeOf: string,
  wornNow: readonly Trophy[],
  pushed: readonly string[] = [],
): Trophy[] | null {
  const worn = pushedFirst(wornNow, pushed);
  const removed = tried.find((t) => t.of === removeOf);
  const next = tried.filter((t) => t.of !== removeOf);
  if (removed !== undefined) {
    const usedPlaces = new Set<TrophyPlace>(next.map((t) => t.place));
    let restored = false;
    if (!usedPlaces.has(removed.place)) {
      const samePlace = worn.find(
        (w) => w.place === removed.place && !next.some((t) => t.of === w.of),
      );
      if (samePlace !== undefined) {
        next.push(samePlace);
        usedPlaces.add(samePlace.place);
        restored = true;
      }
    }
    if (!restored && tried.length >= MAX_TROPHIES && next.length < MAX_TROPHIES) {
      const evicted = worn.find(
        (w) => !next.some((t) => t.of === w.of) && !usedPlaces.has(w.place),
      );
      if (evicted !== undefined) {
        next.push(evicted);
      }
    }
  }
  return sameTrophies(next, worn) ? null : next;
}

/** The achievements screen's data for the trophies, once `wanted`, and a launcher
 * achievement's name; null while it comes or when there is none. */
export function useTrophyView(
  wanted: boolean,
): { view: AchievementsView; name: (id: string) => string } | null {
  const [view, setView] = useState<AchievementsView | null>(null);
  useEffect(() => {
    if (!wanted || view !== null) return;
    let live = true;
    ipc
      .achievementsView(language())
      .then(async (v) => {
        if (v !== null) await learnSent(v.sent, drawsOwn);
        if (live && v !== null) setView(v);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [wanted, view]);
  return useMemo(() => {
    if (view === null) return null;
    const items = new Map(view.groups.flatMap((g) => g.items).map((i) => [i.id, i]));
    const name = (id: string) => {
      const item = items.get(id);
      return (item === undefined ? null : words(item)?.name) ?? id;
    };
    return { view, name };
  }, [view]);
}
