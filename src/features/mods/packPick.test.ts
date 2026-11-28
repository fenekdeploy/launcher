import { describe, expect, it } from 'vitest';
import type { ModsPackItem } from '../../lib/contracts';
import { libraries, neededBy, startPick, tick, ticked, untick, unticked } from './packPick';

function item(
  path: string,
  project: string | null,
  over: Partial<ModsPackItem> = {},
): ModsPackItem {
  return {
    path,
    kind: 'mod',
    name: path.split('/').pop() ?? path,
    title: null,
    icon: null,
    projectId: project,
    optional: false,
    requires: [],
    library: false,
    size: 1,
    ...over,
  };
}

// Create needs Flywheel, Flywheel needs a library; Extra needs Create.
const api = item('mods/api.jar', 'api', { library: true });
const flywheel = item('mods/flywheel.jar', 'fly', { requires: ['api'] });
const create = item('mods/create.jar', 'create', { requires: ['fly', 'api'] });
const extra = item('mods/extra.jar', 'extra', { requires: ['create'], optional: true });
const plain = item('mods/plain.jar', null);
const items = [api, flywheel, create, extra, plain];

describe('the pick of a pack’s files', () => {
  it('starts with what the author marked optional unticked', () => {
    const pick = startPick(items);
    expect([...pick.off]).toEqual(['mods/extra.jar']);
    expect(ticked(pick)).toBe(4);
    expect([...libraries(items)]).toEqual(['mods/api.jar']);
  });

  it('names every ticked file that needs one, through others', () => {
    const pick = tick(startPick(items), extra.path);
    const needing = neededBy(pick, api.path).map((i) => i.path);
    expect(needing.sort()).toEqual(['mods/create.jar', 'mods/extra.jar', 'mods/flywheel.jar']);
    expect(neededBy(pick, plain.path)).toEqual([]);
  });

  it('unticks alone or with what needs it, and ticking brings back what is needed', () => {
    const all = tick(startPick(items), extra.path);
    const alone = untick(all, flywheel.path, false);
    expect([...alone.off]).toEqual(['mods/flywheel.jar']);
    const withNeeding = untick(all, api.path, true);
    expect(unticked(withNeeding)).toEqual([
      'mods/api.jar',
      'mods/create.jar',
      'mods/extra.jar',
      'mods/flywheel.jar',
    ]);
    const back = tick(withNeeding, extra.path);
    expect(unticked(back)).toEqual([]);
  });

  it('sends only files of the pack', () => {
    const pick = { items, off: new Set(['mods/extra.jar', 'mods/elsewhere.jar']) };
    expect(unticked(pick)).toEqual(['mods/extra.jar']);
  });
});
