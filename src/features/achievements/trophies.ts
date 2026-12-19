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
import { ownModelAt, trophyShape } from './trophyShape';

export { formOf, ownModelAt, trophyShape, type TrophyShape } from './trophyShape';
import { parseDecorModel } from '../skins/decorModel';
import { loadImage } from '../skins/textures';
import { ipc } from '../../lib/ipc';
import { language } from '../../lib/strings';
import { drawsOwn } from './icons';
import { learnSent } from './sent';
import { words } from './words';

/** The largest icon side used; a larger one is drawn smaller. */
const MAX_SIDE = 16;
/** The most boxes a model may have (as the mod's). */
const MAX_BOXES = 64;
/** The side of a built trophy's texture. */
const TEX = 64;
/** Where the plain colours sit in it: strap leather, chain, ring gold. */
const LEATHER_U = 48;
const CHAIN_U = 52;
const GOLD_U = 56;
const COLOURS: [number, string][] = [
  [LEATHER_U, '#7a5230'],
  [CHAIN_U, '#a8a8b4'],
  [GOLD_U, '#e6b43c'],
];

/** An icon's pixels, at most [`MAX_SIDE`] a side. */
export interface Pixels {
  width: number;
  height: number;
  rgba: Uint8ClampedArray;
  canvas: HTMLCanvasElement;
}

const pixelsOf = new Map<string, Promise<Pixels>>();

/** The pixels of an icon (`data:` URL), read once. */
export function iconPixels(src: string): Promise<Pixels> {
  let asked = pixelsOf.get(src);
  if (asked === undefined) {
    asked = loadImage(src).then((image) => {
      const scale = Math.min(1, MAX_SIDE / Math.max(image.width, image.height, 1));
      const width = Math.max(1, Math.round(image.width * scale));
      const height = Math.max(1, Math.round(image.height * scale));
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const g = canvas.getContext('2d');
      if (g === null) throw new Error('canvas');
      g.imageSmoothingEnabled = false;
      g.drawImage(image, 0, 0, width, height);
      return { width, height, rgba: g.getImageData(0, 0, width, height).data, canvas };
    });
    pixelsOf.set(src, asked);
    asked.catch(() => pixelsOf.delete(src));
  }
  return asked;
}

// The medal: our own picture, for an item whose icon is not known (as the mod's).
const MEDAL = [
  '..rr..bb..',
  '..rrr.bb..',
  '...rrbb...',
  '....rb....',
  '...yyyy...',
  '..yYYYYy..',
  '.yYyyyyYy.',
  '.yYyYYyYy.',
  '.yYyYYyYy.',
  '.yYyyyyYy.',
  '..yYYYYy..',
  '...yyyy...',
];
const MEDAL_COLOURS: Record<string, [number, number, number]> = {
  r: [0xc8, 0x42, 0x3a],
  b: [0x3a, 0x6e, 0xc8],
  y: [0xb8, 0x86, 0x2b],
  Y: [0xf2, 0xc9, 0x4c],
};

/** The medal's pixels. */
export function medalPixels(): Pixels {
  const height = MEDAL.length;
  const width = MEDAL[0]?.length ?? 0;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const rgba = new Uint8ClampedArray(width * height * 4);
  MEDAL.forEach((row, y) => {
    for (let x = 0; x < row.length; x += 1) {
      const colour = MEDAL_COLOURS[row.charAt(x)];
      if (colour !== undefined) rgba.set([...colour, 255], (y * width + x) * 4);
    }
  });
  canvas.getContext('2d')?.putImageData(new ImageData(rgba, width, height), 0, 0);
  return { width, height, rgba, canvas };
}

const solid = (p: Pixels, x: number, y: number) => (p.rgba[(y * p.width + x) * 4 + 3] ?? 0) > 16;

type Vec = [number, number, number];
type Square = [number, number, number, number];
interface Box {
  bone: number;
  pivot: Vec;
  rot: Vec;
  from: Vec;
  to: Vec;
  uv: Square[];
}

const plain = (u: number): Square => [u + 1, 1, u + 3, 3];

/** A box around `centre` of `size`, turned by `roll`; faces east, west, up, down, south,
 * north (one for all, or six). */
function box(bone: number, centre: Vec, size: Vec, roll: number, ...faces: Square[]): Box {
  return {
    bone,
    pivot: centre,
    rot: [0, 0, roll],
    from: [-size[0] / 2, -size[1] / 2, -size[2] / 2],
    to: [size[0] / 2, size[1] / 2, size[2] / 2],
    uv: [0, 1, 2, 3, 4, 5].map((i) => (faces.length === 1 ? faces[0] : faces[i]) ?? [0, 0, 0, 0]),
  };
}

/** The icon one pixel (`depth`) deep, `side` wide, around its bone: a box for each
 * rectangle of solid pixels (runs of a row joined with the same run of the rows below). */
function pushOut(boxes: Box[], bone: number, p: Pixels, side: number, depth: number) {
  const s = side / Math.max(p.width, p.height);
  const used = new Array<boolean>(p.width * p.height).fill(false);
  const free = (x: number, y: number) => solid(p, x, y) && !used[y * p.width + x];
  const sameRun = (x0: number, x1: number, y: number) => {
    // The row's run is wider: it makes its own box.
    if ((x0 > 0 && free(x0 - 1, y)) || (x1 < p.width && free(x1, y))) return false;
    for (let x = x0; x < x1; x += 1) if (!free(x, y)) return false;
    return true;
  };
  for (let y = 0; y < p.height && boxes.length < MAX_BOXES; y += 1) {
    let x = 0;
    while (x < p.width && boxes.length < MAX_BOXES) {
      if (!free(x, y)) {
        x += 1;
        continue;
      }
      const x0 = x;
      while (x < p.width && free(x, y)) x += 1;
      const x1 = x;
      let y1 = y + 1;
      while (y1 < p.height && sameRun(x0, x1, y1)) y1 += 1;
      for (let yy = y; yy < y1; yy += 1) {
        for (let xx = x0; xx < x1; xx += 1) used[yy * p.width + xx] = true;
      }
      const hw = ((x1 - x0) / 2) * s;
      const hh = ((y1 - y) / 2) * s;
      boxes.push({
        bone,
        pivot: [-((x0 + x1) / 2 - p.width / 2) * s, (p.height / 2 - (y + y1) / 2) * s, 0],
        rot: [0, 0, 0],
        from: [-hw, -hh, -depth / 2],
        to: [hw, hh, depth / 2],
        // East, west, up, down, south (the back, mirrored), north (the front).
        uv: [
          [x0, y, x0 + 1, y1],
          [x1 - 1, y, x1, y1],
          [x0, y, x1, y + 1],
          [x0, y1 - 1, x1, y1],
          [x1, y, x0, y1],
          [x0, y, x1, y1],
        ],
      });
    }
  }
}

const bone = (parent: number | null, pivot: Vec, roll: number) => ({
  attach: 'body',
  parent,
  pivot,
  rot: [0, 0, roll],
});

/** A built trophy's model, as the mod builds it: on the back the icon one pixel deep,
 * slanted, on a strap across the chest; on a hip a block (`block`) as a small cube on a
 * chain, anything else as a charm on a ring. +x is the player's left. */
export function trophyModel(
  p: Pixels,
  place: 'back' | 'hip_right' | 'hip_left',
  block: boolean,
): unknown {
  const boxes: Box[] = [];
  const bones = [bone(null, [0, 0, 0], 0)];
  if (place === 'back') {
    // Out past a cape, as a cosmetic for the back is.
    bones.push(bone(0, [-0.5, -4.5, 3.6], -0.35));
    boxes.push(box(0, [0.2, -5.2, -2.45], [0.9, 12.8, 0.3], -0.63, plain(LEATHER_U)));
    boxes.push(box(0, [0.2, -5.2, 2.45], [0.9, 12.8, 0.3], 0.63, plain(LEATHER_U)));
    pushOut(boxes, 1, p, 7, 0.45);
  } else {
    const x = place === 'hip_left' ? 2.9 : -2.9;
    boxes.push(box(0, [x, -10.6, -2.55], [0.3, 0.9, 0.3], 0, plain(CHAIN_U)));
    if (block) {
      boxes.push(box(0, [x, -11.25, -2.55], [0.6, 0.3, 0.3], 0, plain(CHAIN_U)));
      const side: Square = [0, 0, MAX_SIDE, MAX_SIDE];
      const top: Square = [MAX_SIDE, 0, 2 * MAX_SIDE, MAX_SIDE];
      const front: Square = [MAX_SIDE, 0, 0, MAX_SIDE];
      boxes.push(box(0, [x, -12.4, -2.75], [2, 2, 2], 0, side, side, top, top, side, front));
    } else {
      boxes.push(box(0, [x, -10.3, -2.4], [1.4, 0.3, 0.3], 0, plain(GOLD_U)));
      bones.push(bone(0, [x, -12.4, -2.7], 0));
      pushOut(boxes, 1, p, 2.4, 0.4);
    }
  }
  return { v: 1, tex: [TEX, TEX], bones, boxes };
}

/** A built trophy's texture: the icon (a block's side), a block's top beside it, the
 * plain colours. */
export function trophyTexture(icon: Pixels, top: Pixels | null): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = TEX;
  canvas.height = TEX;
  const g = canvas.getContext('2d');
  if (g === null) return canvas;
  g.imageSmoothingEnabled = false;
  const fit = (p: Pixels, u: number) => {
    // A block's faces fill their 16 px square, as the mod's do.
    const side = top === null ? p.width : MAX_SIDE;
    g.drawImage(p.canvas, u, 0, side, top === null ? p.height : MAX_SIDE);
  };
  fit(icon, 0);
  fit(top ?? icon, MAX_SIDE);
  for (const [u, colour] of COLOURS) {
    g.fillStyle = colour;
    g.fillRect(u, 0, 4, 4);
  }
  return canvas;
}

/** The card's picture of a trophy: the icon tilted, with its depth below it. */
export function trophyPicture(p: Pixels): string {
  const canvas = document.createElement('canvas');
  canvas.width = 96;
  canvas.height = 96;
  const g = canvas.getContext('2d');
  if (g === null) return '';
  const px = 64 / Math.max(p.width, p.height);
  g.imageSmoothingEnabled = false;
  g.translate(48, 46);
  g.rotate(-0.18);
  g.translate((-p.width * px) / 2, (-p.height * px) / 2);
  g.filter = 'brightness(0.55)';
  for (let d = 4; d > 0; d -= 1) {
    g.drawImage(p.canvas, d * 1.2, d * 1.2, p.width * px, p.height * px);
  }
  g.filter = 'none';
  g.drawImage(p.canvas, 0, 0, p.width * px, p.height * px);
  return canvas.toDataURL('image/png');
}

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

/** The trophies to send to the server when wearing `tried`: drops locked trial trophies
 * and restores any worn trophy displaced by a locked trial on the same place or by the
 * [`MAX_TROPHIES`] cap. */
export function wearableTrophiesOf(
  tried: readonly Trophy[],
  worn: readonly Trophy[],
  entries: readonly TrophyEntry[] | null,
): Trophy[] {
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
  worn: readonly Trophy[],
): Trophy[] | null {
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
