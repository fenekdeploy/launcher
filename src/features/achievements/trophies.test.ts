import { describe, expect, it } from 'vitest';
import type { AchievementsView, DecorCatalog, DecorItem, Trophy } from '../../lib/contracts';
import { parseDecorModel } from '../skins/decorModel';
import {
  type Pixels,
  type TrophyEntry,
  formOf,
  ownModelAt,
  pushedByLocked,
  removeTriedTrophy,
  sameTrophies,
  toggleTrophy,
  trophiesOf,
  trophyModel,
  trophyShape,
  wearTrophies,
  wearableTrophiesOf,
  withWornTrophies,
} from './trophies';

function pixels(rows: string[]): Pixels {
  const width = rows[0]?.length ?? 0;
  const rgba = new Uint8ClampedArray(width * rows.length * 4);
  rows.forEach((row, y) => {
    for (let x = 0; x < width; x += 1) rgba[(y * width + x) * 4 + 3] = row[x] === '#' ? 255 : 0;
  });
  return { width, height: rows.length, rgba, canvas: {} as HTMLCanvasElement };
}

const own = (id: string, place: DecorItem['place'], left?: boolean): DecorItem => ({
  id,
  slot: 'waist',
  unlock: 'trophy',
  achievement: null,
  autoColour: false,
  preview: 'a'.repeat(64),
  model: 'b'.repeat(64),
  slim: null,
  texture: { hash: 'c'.repeat(64), width: 64, height: 64, frames: 1, frameMs: [] },
  slots: null,
  place,
  otherHip: left === undefined ? null : { model: 'd'.repeat(64), left },
});

const catalog: DecorCatalog = {
  items: [],
  trophyItems: [
    own('fishing_bobber', 'head'),
    own('hunter_star', 'chest'),
    own('mini_bucket__water', 'hip', false),
  ],
  trophyForms: {
    items: { 'minecraft:fishing_rod': 'fishing_bobber', 'minecraft:fishy': 'gone_item' },
    rules: [
      ['_sword', 'hunter_star'],
      ['_pickaxe', 'back'],
      ['_bucket', 'mini_bucket__water'],
    ],
    default: 'charm',
  },
};

describe('trophies', () => {
  it('build a charm, a cube and a tool on the back as the mod builds them', () => {
    const p = pixels(['#..#', '####', '....', '.##.']);
    const charm = trophyModel(p, 'hip_left', false) as {
      boxes: { pivot: number[] }[];
      bones: { attach: string; pivot: number[] }[];
    };
    // A chain, a ring and the icon's rectangles (the middle row and three runs).
    expect(charm.boxes).toHaveLength(2 + 4);
    expect(charm.bones.every((b) => b.attach === 'body')).toBe(true);
    expect(charm.bones[1]?.pivot[0]).toBe(2.9);
    expect(parseDecorModel(charm)).not.toBeNull();
    const cube = trophyModel(p, 'hip_right', true) as { boxes: { pivot: number[] }[] };
    expect(cube.boxes).toHaveLength(3);
    expect(cube.boxes[2]?.pivot).toEqual([-2.9, -12.4, -2.75]);
    expect(parseDecorModel(cube)).not.toBeNull();
    // Half a block hangs as half a cube, from the same chain.
    const low = trophyModel(pixels(['....', '....', '####', '#..#']), 'hip_right', true) as {
      boxes: { pivot: number[]; from: number[]; uv: number[][] }[];
    };
    expect(low.boxes[2]?.pivot).toEqual([-2.9, -11.9, -2.75]);
    expect(low.boxes[2]?.from[1]).toBe(-0.5);
    expect(low.boxes[2]?.uv[0]).toEqual([0, 8, 16, 16]);
    const back = trophyModel(p, 'back', false) as { boxes: unknown[] };
    expect(back.boxes).toHaveLength(2 + 4);
    // A filled square is one box.
    const full = pixels(Array.from({ length: 16 }, () => '#'.repeat(16)));
    expect((trophyModel(full, 'back', false) as { boxes: unknown[] }).boxes).toHaveLength(3);
    const busy = pixels(
      Array.from({ length: 16 }, (_, y) => (y % 2 === 0 ? '#.' : '.#').repeat(8)),
    );
    expect((trophyModel(busy, 'back', false) as { boxes: unknown[] }).boxes).toHaveLength(64);
  });

  it('find a shape by item, then by ending, then the default', () => {
    const forms = catalog.trophyForms;
    expect(formOf('minecraft:fishing_rod', forms)).toBe('fishing_bobber');
    expect(formOf('minecraft:diamond_sword', forms)).toBe('hunter_star');
    expect(formOf('create:wrench_pickaxe', forms)).toBe('back');
    expect(formOf('minecraft:bucket', forms)).toBe('mini_bucket__water');
    expect(formOf('minecraft:diamond', forms)).toBe('charm');
    expect(formOf('minecraft:constructor', forms)).toBe('charm');
    expect(trophyShape('minecraft:fishing_rod', catalog).at).toBe('head');
    expect(trophyShape('minecraft:iron_pickaxe', catalog)).toEqual({ at: 'back', own: null });
    // A shape this launcher's catalog does not have hangs as a charm, as before it.
    expect(trophyShape('minecraft:fishy', catalog)).toEqual({ at: 'hip', own: null });
    expect(trophyShape('minecraft:fishing_rod', null)).toEqual({ at: 'hip', own: null });
  });

  it('hang a hip item drawn for one hip on the other with its moved copy', () => {
    const bucket = catalog.trophyItems[2] as DecorItem;
    expect(ownModelAt(bucket, 'hip_right')).toBe('b'.repeat(64));
    expect(ownModelAt(bucket, 'hip_left')).toBe('d'.repeat(64));
    expect(ownModelAt(catalog.trophyItems[0] as DecorItem, 'head')).toBe('b'.repeat(64));
  });

  it('put each where its shape sits, hips right then left, three at most', () => {
    const entry = (of: string, item: string) => ({ of, item });
    let worn: Trophy[] = wearTrophies(
      [
        entry('a', 'minecraft:diamond'),
        entry('b', 'minecraft:emerald'),
        entry('c', 'minecraft:fishing_rod'),
      ],
      catalog,
    );
    expect(worn.map((t) => [t.of, t.place])).toEqual([
      ['a', 'hip_right'],
      ['b', 'hip_left'],
      ['c', 'head'],
    ]);
    // A third hip one takes the place of the hip one worn longest.
    worn = toggleTrophy(worn, entry('d', 'minecraft:gold_ingot'), catalog);
    expect(worn.map((t) => [t.of, t.place])).toEqual([
      ['b', 'hip_left'],
      ['c', 'head'],
      ['d', 'hip_right'],
    ]);
    // A fourth place: the one worn longest comes off.
    worn = toggleTrophy(worn, entry('e', 'minecraft:iron_pickaxe'), catalog);
    expect(worn.map((t) => [t.of, t.place])).toEqual([
      ['c', 'head'],
      ['d', 'hip_right'],
      ['e', 'back'],
    ]);
    // The same place: instead of the one there.
    worn = toggleTrophy(worn, entry('f', 'minecraft:fishing_rod'), catalog);
    expect(worn.map((t) => t.of)).toEqual(['d', 'e', 'f']);
    expect(
      toggleTrophy(worn, entry('e', 'minecraft:iron_pickaxe'), catalog).map((t) => t.of),
    ).toEqual(['d', 'f']);
  });

  it('list the simple achievements and every advancement without a cosmetic, held first', () => {
    const view = {
      groups: [
        {
          id: 'start',
          items: [
            {
              id: 'first_game',
              icon: 'x',
              earnedAt: null,
              need: 1,
              progress: null,
              trophy: 'minecraft:grass_block',
            },
            { id: 'hours_100', icon: 'x', earnedAt: 1, need: 100, progress: null, trophy: null },
          ],
        },
      ],
      collection: {
        game: {
          done: 1,
          total: 3,
          tabs: [
            {
              id: 'minecraft:story/root',
              title: 'Minecraft',
              icon: null,
              origin: 'game',
              done: 1,
              total: 3,
              items: [
                {
                  id: 'minecraft:story/mine_diamond',
                  title: 'Diamonds!',
                  description: null,
                  icon: 'minecraft:diamond',
                  frame: 'task',
                  done: true,
                  parts: null,
                },
                {
                  id: 'minecraft:end/elytra',
                  title: 'Sky',
                  description: null,
                  icon: 'minecraft:elytra',
                  frame: 'goal',
                  done: false,
                  parts: null,
                },
                {
                  id: 'minecraft:story/secret',
                  title: null,
                  description: null,
                  icon: null,
                  frame: 'task',
                  done: false,
                  parts: null,
                },
              ],
            },
          ],
        },
        mods: { done: 0, total: 0, tabs: [] },
        icons: {},
        blocks: {},
      },
      places: {},
      seenUntil: 0,
      sent: {},
    } as unknown as AchievementsView;
    const list = trophiesOf(
      view,
      (id) => `name ${id}`,
      (id) => id === 'minecraft:end/elytra',
    );
    expect(list.map((t) => [t.of, t.held])).toEqual([
      ['minecraft:story/mine_diamond', true],
      ['first_game', false],
    ]);
    expect(list[1]?.name).toBe('name first_game');
  });

  it('restores worn trophies displaced by a locked trophy preview on the same place or past the cap', () => {
    const entries: TrophyEntry[] = [
      { of: 'worn_back', item: 'minecraft:iron_pickaxe', name: 'Pick', held: true },
      { of: 'worn_right', item: 'minecraft:diamond', name: 'Dia', held: true },
      { of: 'worn_head', item: 'minecraft:fishing_rod', name: 'Rod', held: true },
      { of: 'locked_back', item: 'minecraft:diamond_pickaxe', name: 'Locked Pick', held: false },
      { of: 'locked_chest', item: 'minecraft:diamond_sword', name: 'Locked Sword', held: false },
      { of: 'locked_left', item: 'minecraft:emerald', name: 'Locked Em', held: false },
    ];
    // 1. Same-place displacement: locked back trophy replaces worn back trophy.
    const worn1: Trophy[] = [
      { of: 'worn_back', item: 'minecraft:iron_pickaxe', place: 'back' },
      { of: 'worn_right', item: 'minecraft:diamond', place: 'hip_right' },
    ];
    const tried1 = toggleTrophy(
      worn1,
      { of: 'locked_back', item: 'minecraft:diamond_pickaxe' },
      catalog,
    );
    expect(sameTrophies(wearableTrophiesOf(tried1, worn1, entries), worn1)).toBe(true);
    expect(removeTriedTrophy(tried1, 'locked_back', worn1)).toBeNull();

    // 2. MAX_TROPHIES cap displacement: 3 worn trophies + 1 locked chest trophy evicts oldest.
    const worn3: Trophy[] = [
      { of: 'worn_back', item: 'minecraft:iron_pickaxe', place: 'back' },
      { of: 'worn_right', item: 'minecraft:diamond', place: 'hip_right' },
      { of: 'worn_head', item: 'minecraft:fishing_rod', place: 'head' },
    ];
    const tried3 = toggleTrophy(
      worn3,
      { of: 'locked_chest', item: 'minecraft:diamond_sword' },
      catalog,
    );
    expect(tried3.some((t) => t.of === 'worn_back')).toBe(false);
    expect(sameTrophies(wearableTrophiesOf(tried3, worn3, entries), worn3)).toBe(true);
    expect(removeTriedTrophy(tried3, 'locked_chest', worn3)).toBeNull();

    // 3. Explicit unequip below cap + locked preview on another place must NOT restore the unequipped one.
    const unequipped = toggleTrophy(
      worn1,
      { of: 'worn_back', item: 'minecraft:iron_pickaxe' },
      catalog,
    );
    const triedBelowCap = toggleTrophy(
      unequipped,
      { of: 'locked_left', item: 'minecraft:emerald' },
      catalog,
    );
    expect(wearableTrophiesOf(triedBelowCap, worn1, entries).map((t) => t.of)).toEqual([
      'worn_right',
    ]);
    expect(removeTriedTrophy(triedBelowCap, 'locked_left', worn1)?.map((t) => t.of)).toEqual([
      'worn_right',
    ]);
  });
});

describe('pushedByLocked', () => {
  it('brings back the trophy a locked try-on pushed off, not the one the player took off', () => {
    const entries: TrophyEntry[] = [
      { of: 'worn_back', item: 'minecraft:iron_pickaxe', name: 'Pick', held: true },
      { of: 'worn_right', item: 'minecraft:diamond', name: 'Dia', held: true },
      { of: 'worn_head', item: 'minecraft:fishing_rod', name: 'Rod', held: true },
      { of: 'held_em', item: 'minecraft:emerald', name: 'Em', held: true },
      { of: 'locked_chest', item: 'minecraft:diamond_sword', name: 'Sword', held: false },
    ];
    const worn: Trophy[] = [
      { of: 'worn_back', item: 'minecraft:iron_pickaxe', place: 'back' },
      { of: 'worn_right', item: 'minecraft:diamond', place: 'hip_right' },
      { of: 'worn_head', item: 'minecraft:fishing_rod', place: 'head' },
    ];
    // Takes one off, puts another of their own on, then tries a locked one past the cap.
    const off = toggleTrophy(worn, { of: 'worn_back', item: 'minecraft:iron_pickaxe' }, catalog);
    const own = toggleTrophy(off, { of: 'held_em', item: 'minecraft:emerald' }, catalog);
    const tried = toggleTrophy(
      own,
      { of: 'locked_chest', item: 'minecraft:diamond_sword' },
      catalog,
    );
    const pushed = pushedByLocked(own, tried, entries);
    expect(pushed).toEqual(['worn_right']);
    expect(
      wearableTrophiesOf(tried, worn, entries, pushed)
        .map((t) => t.of)
        .sort(),
    ).toEqual(['held_em', 'worn_head', 'worn_right']);
    expect(
      removeTriedTrophy(tried, 'locked_chest', worn, pushed)
        ?.map((t) => t.of)
        .sort(),
    ).toEqual(['held_em', 'worn_head', 'worn_right']);
  });
});

describe('withWornTrophies', () => {
  it('keeps worn trophies on the places a blind trial leaves free, up to the cap', () => {
    const tried: Trophy[] = [{ of: 'a', item: 'minecraft:diamond', place: 'back' }];
    const worn: Trophy[] = [
      { of: 'b', item: 'minecraft:emerald', place: 'back' },
      { of: 'c', item: 'minecraft:apple', place: 'hip_left' },
      { of: 'a', item: 'minecraft:diamond', place: 'hip_right' },
    ];
    expect(withWornTrophies(tried, worn)).toEqual([tried[0], worn[1]]);
  });
});
