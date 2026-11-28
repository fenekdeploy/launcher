import { describe, expect, it } from 'vitest';
import type { InstanceLabel } from '../../lib/contracts';
import { groupsOf, isCollapsed, labelsOf, sections, withLabel, without } from './shelf';

const compare = new Intl.Collator('en', { sensitivity: 'base' }).compare;
const item = (id: string, group = '', labels: string[] = []) => ({ id, group, labels });

describe('installation groups and labels', () => {
  it('keeps one section without a heading when nobody has a group', () => {
    const list = [item('a'), item('b')];
    expect(sections(list, compare)).toEqual([{ group: '', items: list }]);
    expect(sections([], compare)).toEqual([{ group: '', items: [] }]);
  });

  it('cuts the list into groups by name, without case, the ungrouped last', () => {
    const list = [item('a', 'Сборки'), item('b'), item('c', 'PvP'), item('d', 'сборки')];
    const parts = sections(list, compare);
    expect(parts.map((p) => p.group)).toEqual(['PvP', 'Сборки', '']);
    expect(parts[1]?.items.map((i) => i.id)).toEqual(['a', 'd']);
    expect(parts[2]?.items.map((i) => i.id)).toEqual(['b']);
    expect(groupsOf(list, compare)).toEqual(['PvP', 'Сборки']);
  });

  it('reads folded groups without case, and the ungrouped by the empty name', () => {
    expect(isCollapsed(['тесты'], 'Тесты')).toBe(true);
    expect(isCollapsed(['Тесты'], '')).toBe(false);
    expect(isCollapsed([''], '')).toBe(true);
    expect(isCollapsed([''], 'PvP')).toBe(false);
  });

  it('shows known labels only and filters by one', () => {
    const known: InstanceLabel[] = [
      { id: 'p', name: 'PvP', color: 'red' },
      { id: 's', name: 'Сервер', color: 'blue' },
    ];
    expect(labelsOf({ labels: ['s', 'gone', 'p'] }, known).map((l) => l.name)).toEqual([
      'Сервер',
      'PvP',
    ]);
    const list = [item('a', '', ['p']), item('b', '', ['s']), item('c')];
    expect(withLabel(list, 'p').map((i) => i.id)).toEqual(['a']);
    expect(withLabel(list, null)).toHaveLength(3);
    expect(without({ a: 1, b: 2 }, 'a')).toEqual({ b: 2 });
  });
});
