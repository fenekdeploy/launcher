// The cosmetics achievements open (with): the catalog names, for a reward or
// special item, the achievement that opens it, and the skins service opens it for an
// account that holds that achievement. Here: which items each achievement brings, their
// pictures and names, the player's own skin for the stage, and putting them on.
import { createContext, useContext, useEffect, useMemo, useState } from 'react';
import type { DecorCatalog, DecorItem, DecorMine, Trophy } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { DECOR_GROUP, decorName, useDecorCatalog } from '../skins/decorData';
import { MEDAL_ICON, NO_LOOKS, type TrophyLooks, useIconPicture } from './trophies';
import { trophyShape } from './trophyShape';

/** The items each achievement opens, in the catalog's order. */
export type Rewards = ReadonlyMap<string, readonly DecorItem[]>;

const NONE: Rewards = new Map();

/** The cosmetics each achievement brings, for the cards of the screen. */
export const RewardsContext = createContext<Rewards>(NONE);

/** What the core drew of the items (icons, a block's faces), for the trophies on the
 * cards and stages. */
export const TrophyLooksContext = createContext<TrophyLooks>(NO_LOOKS);

/** The first cosmetic an achievement brings, if any. */
export function useReward(id: string): DecorItem | undefined {
  return useContext(RewardsContext).get(id)?.[0];
}

export function rewardsOf(catalog: DecorCatalog | null): Rewards {
  if (catalog === null) return NONE;
  const out = new Map<string, DecorItem[]>();
  for (const item of catalog.items) {
    if (item.achievement === null || item.unlock === 'free') continue;
    const list = out.get(item.achievement) ?? [];
    list.push(item);
    out.set(item.achievement, list);
  }
  return out;
}

/** The catalog, once `wanted`, and the rewards in it; none while it loads or failed. */
export function useRewards(wanted = true): { catalog: DecorCatalog | null; rewards: Rewards } {
  const asked = useDecorCatalog(wanted);
  const catalog = typeof asked === 'object' ? asked : null;
  const rewards = useMemo(() => rewardsOf(catalog), [catalog]);
  return { catalog, rewards };
}

/** An item's name, and where it is worn ("Back"). */
export function rewardName(item: DecorItem): string {
  return decorName(item.id);
}

export function slotName(item: DecorItem): string {
  return strings.accounts.skins.decor.filters[DECOR_GROUP[item.slot]];
}

/** How far below the screen a list's cards ask for their pictures. Asked all at once, the
 * whole catalog took a player 20 seconds (2027-01-01). */
export const PICTURES_AHEAD = '400px';

const previews = new Map<string, Promise<string>>();

/** A cosmetic's card picture as a `data:` URL; null while it comes. */
export function useDecorPreview(item: DecorItem | undefined): string | null {
  const hash = item?.preview;
  const [src, setSrc] = useState<{ hash: string; url: string } | null>(null);
  useEffect(() => {
    if (hash === undefined) return;
    let live = true;
    let asked = previews.get(hash);
    if (asked === undefined) {
      asked = ipc.skinsDecorPreview(hash);
      previews.set(hash, asked);
      asked.catch(() => previews.delete(hash));
    }
    asked
      .then((url) => {
        if (live) setSrc({ hash, url });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [hash]);
  return src !== null && src.hash === hash ? src.url : null;
}

/** A trophy's card picture for its game's item: the item's icon pushed out; for an item
 * whose icon the core could not draw (a chest, a bed), its own shape's picture, else the
 * medal, as the game wears it. Null while it comes. */
export function useTrophyPicture(
  item: string,
  icons: Readonly<Record<string, string>>,
): string | null {
  const icon = Object.hasOwn(icons, item) ? icons[item] : undefined;
  const own = useOwnShape(icon === undefined ? item : null);
  const preview = useDecorPreview(own ?? undefined);
  const drawn = useIconPicture(icon ?? (own === null ? MEDAL_ICON : undefined));
  return own === null || own === undefined ? drawn : preview;
}

/** The own trophy shape of an item the core could not draw (`item`, else null): the
 * shape's item, null without one, undefined while the catalog comes. */
function useOwnShape(item: string | null): DecorItem | null | undefined {
  const catalog = useDecorCatalog(item !== null);
  if (item === null) return undefined;
  if (catalog === null) return undefined;
  if (catalog === 'failed') return null;
  return trophyShape(item, catalog).own;
}

/** For an advancement whose item the core could not draw (a chest), its trophy's own
 * shape's picture; null otherwise or while it comes. */
export function useUndrawnPicture(item: string | null): string | null {
  const own = useOwnShape(item);
  return useDecorPreview(own ?? undefined);
}

/** The skin the account wears, as a `data:` URL, and whether its arms are slim; null
 * for none or signed out (the stage draws the plain one), undefined while it comes. */
export function useOwnSkin(): { src: string; slim: boolean } | null | undefined {
  const [skin, setSkin] = useState<{ src: string; slim: boolean } | null | undefined>(undefined);
  useEffect(() => {
    let live = true;
    ipc
      .skinsMine()
      .then(async (worn) =>
        worn.skin === null
          ? null
          : { src: await ipc.skinsTexture(worn.skin.hash), slim: worn.skin.slim },
      )
      .then((own) => {
        if (live) setSkin(own);
      })
      .catch(() => {
        if (live) setSkin(null);
      });
    return () => {
      live = false;
    };
  }, []);
  return skin;
}

/** What the account wears now and may wear; null while it comes or when signed out. */
export function useDecorMine(): [DecorMine | null, (mine: DecorMine) => void, boolean] {
  const [mine, setMine] = useState<DecorMine | null>(null);
  // Whether the answer came, so "not signed in" is told apart from "still asking".
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    let live = true;
    ipc
      .skinsDecorMine()
      .then((m) => {
        if (live) setMine(m);
      })
      .catch(() => undefined)
      .finally(() => {
        if (live) setAsked(true);
      });
    return () => {
      live = false;
    };
  }, []);
  return [mine, setMine, asked];
}

/** The last press of "Put on", done or not. */
let wearing: Promise<unknown> = Promise.resolve();

/** Puts these on over what is worn: each takes its slot from what was there. `trophies`
 * makes the trophies to wear of those worn; without it they stay as they are. One goes
 * after another, whatever window asked: two at once would both read what is worn before
 * either is put on, and one would be lost. */
export function wearRewards(
  ...asked: Parameters<typeof wearOverWorn>
): ReturnType<typeof wearOverWorn> {
  const worn = wearing.then(() => wearOverWorn(...asked));
  wearing = worn.catch(() => undefined);
  return worn;
}

async function wearOverWorn(
  items: readonly DecorItem[],
  catalog: DecorCatalog,
  trophies?: (worn: readonly Trophy[]) => Trophy[],
): Promise<DecorMine> {
  const mine = await ipc.skinsDecorMine();
  const slots = new Set(items.map((i) => i.slot));
  const slotOf = (id: string) => catalog.items.find((i) => i.id === id)?.slot;
  const kept = mine.worn.filter((id) => {
    const slot = slotOf(id);
    return slot !== undefined && !slots.has(slot);
  });
  return ipc.skinsDecorWear([...kept, ...items.map((i) => i.id)], trophies?.(mine.trophies));
}

/** One item per slot, the first of each: what a stage can wear at once. */
export function onePerSlot(items: readonly DecorItem[]): DecorItem[] {
  const seen = new Set<string>();
  return items.filter((i) => {
    if (seen.has(i.slot)) return false;
    seen.add(i.slot);
    return true;
  });
}
