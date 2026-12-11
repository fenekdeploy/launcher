// Our own skins and capes (drawn by code in showcase/): the wardrobe of a player who
// has not signed in to the launcher account yet, to try on at once. Nothing of
// it reaches the skins service: the core takes one as a picked file when it is worn in
// Minecraft or handed to the account's wardrobe after sign-in.
import type { Closet, SkinKind, WardrobeItem } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import bee from './showcase/bee.png?inline';
import ember from './showcase/ember.png?inline';
import fox from './showcase/fox.png?inline';
import frost from './showcase/frost.png?inline';
import gardener from './showcase/gardener.png?inline';
import knight from './showcase/knight.png?inline';
import leaf from './showcase/leaf.png?inline';
import mage from './showcase/mage.png?inline';
import night from './showcase/night.png?inline';
import stars from './showcase/stars.png?inline';
import tide from './showcase/tide.png?inline';

export type ShowcaseKey = keyof typeof strings.accounts.skins.tryOn.names;

interface Showcase {
  key: ShowcaseKey;
  kind: SkinKind;
  src: string;
  width: number;
  frames: number;
}

const LIST: readonly Showcase[] = [
  { key: 'fox', kind: 'skin', src: fox, width: 64, frames: 1 },
  { key: 'knight', kind: 'skin', src: knight, width: 128, frames: 1 },
  { key: 'bee', kind: 'skin', src: bee, width: 64, frames: 2 },
  { key: 'mage', kind: 'skin', src: mage, width: 128, frames: 1 },
  { key: 'gardener', kind: 'skin', src: gardener, width: 64, frames: 1 },
  { key: 'night', kind: 'skin', src: night, width: 64, frames: 3 },
  { key: 'leaf', kind: 'cape', src: leaf, width: 64, frames: 1 },
  { key: 'ember', kind: 'cape', src: ember, width: 64, frames: 1 },
  { key: 'tide', kind: 'cape', src: tide, width: 64, frames: 1 },
  { key: 'stars', kind: 'cape', src: stars, width: 64, frames: 1 },
  { key: 'frost', kind: 'cape', src: frost, width: 64, frames: 1 },
];

/** A made-up id or hash of the given length for one of ours: "5c" then its place,
 * never one the service hands out (those are random or a SHA-256 of a PNG). */
const madeUp = (index: number, length: number) =>
  `5c${index.toString(16).padStart(length - 2, '0')}`;

const hashOf = (index: number) => madeUp(index, 64);

/** Our pictures by their made-up hash: the wardrobe's cards and stage read them here,
 * never from the core. */
export const SHOWCASE_PICTURES: ReadonlyMap<string, string> = new Map(
  LIST.map((item, index) => [hashOf(index), item.src]),
);

/** One of ours by its made-up hash, to hand to the core as a picked file. */
export function showcaseOf(hash: string): { kind: SkinKind; file: string; data: string } | null {
  const index = LIST.findIndex((_, i) => hashOf(i) === hash);
  const item = LIST[index];
  if (item === undefined) return null;
  return {
    kind: item.kind,
    file: `${item.key}.png`,
    data: item.src.slice(item.src.indexOf(',') + 1),
  };
}

/** The wardrobe before sign-in: ours to try on, nothing worn, no sets. */
export function showcaseCloset(): Closet {
  const items: WardrobeItem[] = LIST.map((item, index) => {
    const height = item.kind === 'cape' ? item.width / 2 : item.width * item.frames;
    return {
      id: madeUp(index, 32),
      kind: item.kind,
      name: strings.accounts.skins.tryOn.names[item.key],
      favourite: false,
      // Listed in our order: the first is the newest.
      created: LIST.length - index,
      worn: 0,
      texture: {
        hash: hashOf(index),
        slim: false,
        width: item.width,
        height,
        frames: item.frames,
        frameMs: [],
      },
      basedOn: null,
    };
  });
  return {
    worn: { skin: null, cape: null, uploads: null },
    items,
    sets: [],
    limits: { skins: 30, capes: 10, sets: 20 },
  };
}
