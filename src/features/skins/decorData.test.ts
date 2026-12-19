import { describe, expect, it } from 'vitest';
import type { DecorItem, DecorSlot } from '../../lib/contracts';
import { removeTriedDecor, sameDecorSet, wearableDecorOf, withWornDecor } from './decorData';

function decor(id: string, slot: DecorSlot, unlock: DecorItem['unlock'] = 'reward'): DecorItem {
  return {
    id,
    slot,
    unlock,
    achievement: null,
    autoColour: false,
    preview: 'c'.repeat(64),
    model: 'a'.repeat(64),
    slim: null,
    texture: { hash: 'b'.repeat(64), width: 64, height: 64, frames: 1, frameMs: [100] },
    slots: null,
    place: null,
    otherHip: null,
  };
}

describe('sameDecorSet', () => {
  it('treats lists with the same items in any order as equal', () => {
    expect(sameDecorSet(['a', 'b'], ['b', 'a'])).toBe(true);
    expect(sameDecorSet(['a'], ['a', 'b'])).toBe(false);
    expect(sameDecorSet([], [])).toBe(true);
  });
});

describe('wearableDecorOf', () => {
  const items = [
    decor('fox_ears', 'head', 'free'),
    decor('crown', 'head', 'reward'),
    decor('angel_wings', 'back', 'reward'),
    decor('dragon_wings', 'back', 'reward'),
  ];

  it('keeps unlocked items and skips locked ones', () => {
    expect(wearableDecorOf(['dragon_wings', 'fox_ears'], [], items, [])).toEqual(['fox_ears']);
  });

  it('restores a worn item whose slot was displaced only by a locked trial', () => {
    expect(
      wearableDecorOf(['dragon_wings', 'fox_ears'], ['angel_wings'], items, ['angel_wings']),
    ).toEqual(['fox_ears', 'angel_wings']);
  });

  it('does not restore a worn item explicitly taken off by the player', () => {
    expect(wearableDecorOf(['fox_ears'], ['angel_wings'], items, ['angel_wings'])).toEqual([
      'fox_ears',
    ]);
  });

  it('returns the worn list when only locked items are tried', () => {
    expect(
      wearableDecorOf(['crown', 'dragon_wings'], ['angel_wings'], items, ['angel_wings']),
    ).toEqual(['angel_wings']);
  });
});

describe('removeTriedDecor', () => {
  const items = [
    decor('fox_ears', 'head', 'free'),
    decor('angel_wings', 'back', 'reward'),
    decor('dragon_wings', 'back', 'reward'),
  ];

  it('returns null when removing the item brings the trial back to worn', () => {
    expect(removeTriedDecor(['dragon_wings'], 'dragon_wings', ['angel_wings'], items)).toBeNull();
    expect(removeTriedDecor(['dragon_wings'], 'dragon_wings', [], items)).toBeNull();
  });

  it('keeps other tried items and restores any worn item freed in the removed slot', () => {
    expect(
      removeTriedDecor(['dragon_wings', 'fox_ears'], 'dragon_wings', ['angel_wings'], items),
    ).toEqual(['fox_ears', 'angel_wings']);
  });
});

describe('withWornDecor', () => {
  const items = [
    decor('fox_ears', 'head', 'free'),
    decor('crown', 'head', 'reward'),
    decor('angel_wings', 'back', 'reward'),
  ];

  it('keeps what is worn in the slots a blind trial leaves free', () => {
    expect(withWornDecor(['fox_ears'], ['crown', 'angel_wings'], items)).toEqual([
      'fox_ears',
      'angel_wings',
    ]);
  });

  it('adds nothing twice and skips items the catalog does not know', () => {
    expect(withWornDecor(['angel_wings'], ['angel_wings', 'gone'], items)).toEqual(['angel_wings']);
  });
});
