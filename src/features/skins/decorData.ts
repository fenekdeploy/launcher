// 3D cosmetics: the catalog, names, what is tried on, and the tried items made
// ready for the stage (model, texture in the skin's colours, frames).
import { useEffect, useMemo, useState } from 'react';
import type { DecorCatalog, DecorItem, DecorSlot } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import type { StageDecor } from './decor3d';
import { parseDecorModel } from './decorModel';
import { cutFrames, frameDurations, loadImage } from './textures';

export type DecorFilter = 'all' | 'head' | 'body' | 'back' | 'tail' | 'trophies';
export const DECOR_FILTERS: readonly DecorFilter[] = [
  'all',
  'head',
  'body',
  'back',
  'tail',
  'trophies',
];

/** Which filter shows an item of each slot. */
export const DECOR_GROUP: Record<DecorSlot, Exclude<DecorFilter, 'all' | 'trophies'>> = {
  head: 'head',
  face: 'head',
  neck: 'body',
  shoulder: 'body',
  chest: 'body',
  waist: 'body',
  arm: 'body',
  back: 'back',
  tail: 'tail',
};

let catalogPromise: Promise<DecorCatalog> | null = null;

/** The catalog, asked once while the page lives (again after a failure), from the
 * first time it is `wanted`. */
export function useDecorCatalog(wanted = true): DecorCatalog | null | 'failed' {
  const [catalog, setCatalog] = useState<DecorCatalog | null | 'failed'>(null);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    catalogPromise ??= ipc.skinsDecorCatalog();
    catalogPromise
      .then((c) => {
        // Not a catalog: as a failure, asked again next time.
        if (!Array.isArray((c as Partial<DecorCatalog> | null)?.items)) throw new Error('catalog');
        if (live) setCatalog(c);
      })
      .catch(() => {
        catalogPromise = null;
        if (live) setCatalog('failed');
      });
    return () => {
      live = false;
    };
  }, [wanted]);
  return catalog;
}

/** Items tried on before the account, for the wardrobe to show once signed in. */
let handedOver: string[] = [];

export function handOverDecor(ids: readonly string[]) {
  handedOver = [...ids];
}

/** What was handed over before signing in, once. */
export function takeHandedDecor(): string[] {
  const ids = handedOver;
  handedOver = [];
  return ids;
}

/** An item's name in the player's language; an item newer than this launcher shows its ID. */
export function decorName(id: string): string {
  const names = strings.accounts.skins.decor.items as Record<string, string | undefined>;
  return names[id] ?? id.replace(/_/g, ' ');
}

/** What the stage's title says of the tried items. */
export function decorTitle(ids: readonly string[]): string {
  const d = strings.accounts.skins.decor;
  const first = ids[0];
  if (first === undefined) return d.tryingNone;
  if (ids.length === 1) return decorName(first);
  return d.tryingMore({
    name: decorName(first),
    n: (ids.length - 1).toLocaleString(numberLocale()),
  });
}

/** Whether the account may wear the item. */
export const decorOpen = (item: DecorItem, open: readonly string[]) =>
  item.unlock === 'free' || open.includes(item.id);

/** The tried items with this one put on in its slot, or taken off when it was on. */
export function toggleDecor(
  tried: readonly string[],
  item: DecorItem,
  catalog: DecorCatalog,
): string[] {
  if (tried.includes(item.id)) return tried.filter((id) => id !== item.id);
  const slotOf = (id: string) => catalog.items.find((i) => i.id === id)?.slot;
  return [...tried.filter((id) => slotOf(id) !== item.slot), item.id];
}

/** Whether two cosmetic ID lists hold the same items regardless of order. */
export function sameDecorSet(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id) => b.includes(id));
}

/** `tried` chosen without knowing what the account wears (before it loaded, or before
 * signing in): the worn items stay on in every slot the tried ones leave free. */
export function withWornDecor(
  tried: readonly string[],
  worn: readonly string[],
  items: readonly DecorItem[],
): string[] {
  const slotOf = (id: string) => items.find((i) => i.id === id)?.slot;
  const used = new Set(tried.map(slotOf));
  const next = [...tried];
  for (const id of worn) {
    const slot = slotOf(id);
    if (next.includes(id) || slot === undefined || used.has(slot)) continue;
    next.push(id);
    used.add(slot);
  }
  return next;
}

/** The cosmetics to send to the server when wearing `tried`: keeps every unlocked item
 * and restores any worn item whose slot was only displaced by a locked trial. */
export function wearableDecorOf(
  tried: readonly string[],
  worn: readonly string[],
  items: readonly DecorItem[],
  open: readonly string[],
): string[] {
  const byId = new Map(items.map((i) => [i.id, i]));
  const kept: string[] = [];
  const usedSlots = new Set<DecorSlot>();
  const lockedSlots = new Set<DecorSlot>();
  for (const id of tried) {
    const item = byId.get(id);
    if (item !== undefined && !decorOpen(item, open)) {
      lockedSlots.add(item.slot);
      continue;
    }
    kept.push(id);
    if (item !== undefined) usedSlots.add(item.slot);
  }
  for (const id of worn) {
    if (kept.includes(id)) continue;
    const item = byId.get(id);
    if (item !== undefined && lockedSlots.has(item.slot) && !usedSlots.has(item.slot)) {
      kept.push(id);
      usedSlots.add(item.slot);
    }
  }
  return kept;
}

/** Removes one item from `tried`, restoring any worn item in its slot when free; returns
 * null when the remaining list matches `worn`. */
export function removeTriedDecor(
  tried: readonly string[],
  removeId: string,
  worn: readonly string[],
  items: readonly DecorItem[],
): string[] | null {
  const byId = new Map(items.map((i) => [i.id, i]));
  const next = tried.filter((id) => id !== removeId);
  const removedSlot = byId.get(removeId)?.slot;
  const usedSlots = new Set<DecorSlot>();
  for (const id of next) {
    const item = byId.get(id);
    if (item !== undefined) usedSlots.add(item.slot);
  }
  if (removedSlot !== undefined && !usedSlots.has(removedSlot)) {
    for (const id of worn) {
      if (next.includes(id)) continue;
      const item = byId.get(id);
      if (item?.slot === removedSlot) {
        next.push(id);
        break;
      }
    }
  }
  return sameDecorSet(next, worn) ? null : next;
}

interface Made {
  key: string;
  decor: StageDecor | null;
}

const models = new Map<string, Promise<unknown>>();

/** The model of an item for a skin with slim arms or not. */
export const decorModelFor = (item: DecorItem, slim: boolean) =>
  slim && item.slim ? item.slim : item.model;

/** An item ready for the stage with the model `hash` (one of the item's), coloured for
 * `skin`; null when it cannot be fetched. */
export async function stageDecorOf(
  item: DecorItem,
  hash: string,
  skin: string | null,
  key: string,
): Promise<StageDecor | null> {
  try {
    let model = models.get(hash);
    if (model === undefined) {
      model = ipc.skinsDecorModel(hash);
      models.set(hash, model);
      model.catch(() => models.delete(hash));
    }
    const parsed = parseDecorModel(await model);
    if (parsed === null) return null;
    const src = await ipc.skinsDecorTexture(item.id, skin);
    const image = await loadImage(src);
    const texture = {
      src,
      kind: 'skin' as const,
      slim: false,
      width: item.texture.width,
      height: item.texture.height,
      frames: item.texture.frames,
      frameMs: item.texture.frameMs,
    };
    return {
      key,
      model: parsed,
      frames: {
        key,
        frames: cutFrames(image, texture),
        durations: frameDurations(texture.frames, texture.frameMs),
      },
    };
  } catch {
    return null;
  }
}

/** The tried items ready for the stage, coloured for `skin` (the skin shown, a PNG
 * `data:` URL) and drawn for its arms (`slim`); an item that cannot be fetched is left out. */
export function useStageDecor(
  catalog: DecorCatalog | null,
  ids: readonly string[],
  skin: string | null,
  slim: boolean,
): readonly StageDecor[] {
  const [made, setMade] = useState<readonly Made[]>([]);
  const wanted = useMemo(
    () =>
      catalog === null
        ? []
        : ids
            .map((id) => catalog.items.find((i) => i.id === id))
            .filter((i): i is DecorItem => i !== undefined),
    [catalog, ids],
  );
  const keyOf = (item: DecorItem) =>
    `${item.id}:${item.texture.hash}:${decorModelFor(item, slim)}:${skin ?? ''}`;
  const keys = wanted.map(keyOf).join('|');
  useEffect(() => {
    let live = true;
    const make = async (item: DecorItem): Promise<Made> => {
      const key = keyOf(item);
      return { key, decor: await stageDecorOf(item, decorModelFor(item, slim), skin, key) };
    };
    void Promise.all(wanted.map(make)).then((list) => {
      if (live) setMade(list);
    });
    return () => {
      live = false;
    };
    // `keys` names everything `wanted` and `skin` hold.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keys]);
  return useMemo(
    () =>
      made
        .filter((m) => keys.split('|').includes(m.key))
        .map((m) => m.decor)
        .filter((m): m is StageDecor => m !== null),
    [made, keys],
  );
}
