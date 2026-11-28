import { describe, expect, it } from 'vitest';
import type { ModsMoods } from '../../../lib/contracts';
import {
  blockedBy,
  fit,
  MAX_BLOCKS,
  MAX_BLOCKS_WEAK,
  rulesOf,
  surprise,
  toggle,
  totals,
} from './selection';

function block(key: string, world = false, mods = 3, size = 1000) {
  return { key, titles: {}, notes: {}, picture: null, world, mods, size, checked: 0, projects: [] };
}

const data: Pick<ModsMoods, 'base' | 'blocks' | 'apart'> = {
  base: { mods: 9, size: 5000, projects: [] },
  blocks: [
    block('a'),
    block('b'),
    block('c'),
    block('d'),
    block('e'),
    block('f'),
    block('g'),
    block('biomes', true),
    block('tectonic', true),
    block('spells'),
    block('classes'),
  ],
  apart: [['spells', 'classes']],
};

describe('mood block rules', () => {
  it('lets in up to the maximum, then says so', () => {
    const rules = rulesOf(data, MAX_BLOCKS);
    let chosen: string[] = [];
    for (const key of ['a', 'b', 'c', 'd', 'e', 'f', 'g']) chosen = toggle(chosen, key, rules);
    expect(chosen).toEqual(['a', 'b', 'c', 'd', 'e', 'f']);
    expect(blockedBy('g', chosen, rules)).toEqual({ kind: 'max' });
    // Taking one out opens the way again.
    chosen = toggle(chosen, 'a', rules);
    expect(blockedBy('g', chosen, rules)).toBeNull();
  });

  it('keeps the maximum between one and six, four on a weak computer', () => {
    expect(rulesOf(data, MAX_BLOCKS_WEAK).max).toBe(4);
    expect(rulesOf(data, 40).max).toBe(MAX_BLOCKS);
    expect(rulesOf(data, 0).max).toBe(1);
    expect(rulesOf(data, Number.NaN).max).toBe(1);
  });

  it('takes one block that makes a new world', () => {
    const rules = rulesOf(data, MAX_BLOCKS);
    const chosen = toggle(['a'], 'biomes', rules);
    expect(blockedBy('tectonic', chosen, rules)).toEqual({ kind: 'world', by: 'biomes' });
    expect(toggle(chosen, 'tectonic', rules)).toEqual(['a', 'biomes']);
    // The world reason comes before the count.
    const full = ['a', 'b', 'c', 'd', 'e', 'biomes'];
    expect(blockedBy('tectonic', full, rules)).toEqual({ kind: 'world', by: 'biomes' });
  });

  it('keeps pairs apart either way', () => {
    const rules = rulesOf(data, MAX_BLOCKS);
    expect(blockedBy('classes', ['spells'], rules)).toEqual({ kind: 'apart', by: 'spells' });
    expect(blockedBy('spells', ['classes'], rules)).toEqual({ kind: 'apart', by: 'classes' });
    expect(blockedBy('spells', ['spells'], rules)).toBeNull();
  });

  it('fits a preset that breaks the rules', () => {
    const rules = rulesOf(data, MAX_BLOCKS_WEAK);
    expect(fit(['biomes', 'tectonic', 'spells', 'classes', 'a', 'b', 'c'], rules)).toEqual([
      'biomes',
      'spells',
      'a',
      'b',
    ]);
  });

  it('surprises with three or four blocks that go together', () => {
    const rules = rulesOf(data, MAX_BLOCKS);
    const pool = ['biomes', 'tectonic', 'spells', 'classes', 'a', 'b'];
    let seed = 1;
    const random = () => {
      seed = (seed * 16807) % 2147483647;
      return (seed - 1) / 2147483646;
    };
    for (let i = 0; i < 200; i += 1) {
      const picked = surprise(pool, rules, [], random);
      expect(picked.length === 3 || picked.length === 4).toBe(true);
      expect(new Set(picked).size).toBe(picked.length);
      expect(picked.every((k) => pool.includes(k))).toBe(true);
      expect(picked.filter((k) => k === 'biomes' || k === 'tectonic').length).toBeLessThan(2);
      expect(picked.includes('spells') && picked.includes('classes')).toBe(false);
    }
  });

  it('surprises with something new when there is something new', () => {
    const rules = rulesOf(data, MAX_BLOCKS);
    const current = ['a', 'b', 'c'];
    for (let i = 0; i < 50; i += 1) {
      const picked = surprise(['a', 'b', 'c', 'd'], rules, current);
      expect([...picked].sort()).not.toEqual(current);
    }
  });

  it('never goes past a weak computer’s maximum or a small mood', () => {
    expect(surprise(['a', 'b', 'c', 'd', 'e'], rulesOf(data, 2)).length).toBe(2);
    expect(surprise(['a', 'b'], rulesOf(data, MAX_BLOCKS)).length).toBe(2);
    expect(surprise([], rulesOf(data, MAX_BLOCKS))).toEqual([]);
  });

  it('counts the base with the chosen blocks', () => {
    expect(totals(data, [])).toEqual({ mods: 9, size: 5000 });
    expect(totals(data, ['a', 'biomes', 'unknown'])).toEqual({ mods: 15, size: 7000 });
  });
});
