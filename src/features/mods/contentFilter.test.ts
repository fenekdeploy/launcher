import { describe, expect, it } from 'vitest';
import type { ContentItem, ContentUpdate } from '../../lib/contracts';
import {
  countContentFilters,
  filterAndSortContent,
  isPinnable,
  normalizeContentQuery,
  onPath,
  type ContentFilterContext,
} from './contentFilter';

function item(overrides: Partial<ContentItem> & { path: string; name: string }): ContentItem {
  return {
    folder: 'mods',
    world: null,
    enabled: true,
    size: 1000,
    directory: false,
    projectId: 'proj-1',
    versionId: 'ver-1',
    title: null,
    versionNumber: '1.0.0',
    icon: null,
    dependency: false,
    source: 'modrinth',
    fromPack: false,
    pinned: false,
    ...overrides,
  };
}

function emptyCtx(overrides: Partial<ContentFilterContext> = {}): ContentFilterContext {
  return {
    updatesByPath: new Map(),
    knownByPath: new Map(),
    ownByPath: new Map(),
    unusedNow: new Set(),
    ...overrides,
  };
}

describe('contentFilter', () => {
  it('strips .disabled suffix cleanly and identifies pinnable folders', () => {
    expect(onPath('mods/sodium.jar.disabled')).toBe('mods/sodium.jar');
    expect(onPath('mods/sodium.jar')).toBe('mods/sodium.jar');
    expect(isPinnable(item({ path: 'mods/a.jar', name: 'a.jar', folder: 'mods' }))).toBe(true);
    expect(
      isPinnable(item({ path: 'resourcepacks/a.zip', name: 'a.zip', folder: 'resourcepacks' })),
    ).toBe(true);
    expect(
      isPinnable(item({ path: 'shaderpacks/a.zip', name: 'a.zip', folder: 'shaderpacks' })),
    ).toBe(true);
    expect(
      isPinnable(
        item({
          path: 'saves/World/datapacks/dp.zip',
          name: 'dp.zip',
          folder: 'datapacks',
          world: 'World',
        }),
      ),
    ).toBe(false);
    expect(
      isPinnable(
        item({
          path: 'resourcepacks/unpacked',
          name: 'unpacked',
          folder: 'resourcepacks',
          directory: true,
        }),
      ),
    ).toBe(false);
  });

  it('normalizes search queries, folding U+0451 to U+0435', () => {
    expect(normalizeContentQuery('  Ёлка  ')).toBe('елка');
  });

  it('counts statuses and folders accurately', () => {
    const items = [
      item({ path: 'mods/a.jar', name: 'a.jar', title: 'Alpha', pinned: true }),
      item({
        path: 'mods/b.jar.disabled',
        name: 'b.jar',
        title: 'Beta',
        enabled: false,
        projectId: null,
      }),
      item({ path: 'mods/lib.jar', name: 'lib.jar', title: 'Lib', dependency: true }),
      item({
        path: 'resourcepacks/pack.zip',
        name: 'pack.zip',
        folder: 'resourcepacks',
        title: 'Pack',
      }),
    ];
    const update: ContentUpdate = {
      path: 'mods/lib.jar',
      projectId: 'proj-lib',
      fromVersionId: 'ver-1',
      toVersionId: 'ver-2',
      toNumber: '2.0.0',
    };
    const ctx = emptyCtx({
      updatesByPath: new Map([[update.path, update]]),
      unusedNow: new Set(['mods/lib.jar']),
    });
    const counts = countContentFilters(items, ctx);
    expect(counts).toEqual({
      all: 4,
      enabled: 3,
      disabled: 1,
      updates: 1,
      pinned: 1,
      unused: 1,
      byHand: 1,
      folders: { mods: 3, resourcepacks: 1, shaderpacks: 0, datapacks: 0 },
    });
  });

  it('filters by query (title, own jar name, filename, world, source) and status/folder', () => {
    const items = [
      item({ path: 'mods/sodium.jar', name: 'sodium.jar', title: 'Sodium', size: 500 }),
      item({
        path: 'mods/local.jar.disabled',
        name: 'local.jar',
        enabled: false,
        projectId: null,
        source: null,
        size: 3000,
      }),
      item({
        path: 'saves/Ёжик/datapacks/dp.zip',
        name: 'dp.zip',
        folder: 'datapacks',
        world: 'Ёжик',
        title: 'Terralith',
        size: 2000,
      }),
    ];
    const ctx = emptyCtx({
      ownByPath: new Map([
        ['mods/local.jar', { path: 'mods/local.jar', name: 'Custom Tweaks', version: '1.0' }],
      ]),
    });

    expect(
      filterAndSortContent(items, ctx, { query: 'custom', filter: 'all', sort: 'name' }).map(
        (i) => i.name,
      ),
    ).toEqual(['local.jar']);

    expect(
      filterAndSortContent(items, ctx, { query: 'ежик', filter: 'all', sort: 'name' }).map(
        (i) => i.name,
      ),
    ).toEqual(['dp.zip']);

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'disabled', sort: 'name' }).map(
        (i) => i.name,
      ),
    ).toEqual(['local.jar']);

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'folder:datapacks', sort: 'name' }).map(
        (i) => i.name,
      ),
    ).toEqual(['dp.zip']);
  });

  it('sorts by name, size, disabledFirst, and updatesFirst', () => {
    const items = [
      item({ path: 'mods/z.jar', name: 'z.jar', title: 'Zeta', size: 100 }),
      item({ path: 'mods/a.jar', name: 'a.jar', title: 'Alpha', size: 5000 }),
      item({
        path: 'mods/m.jar.disabled',
        name: 'm.jar',
        title: 'Mid',
        enabled: false,
        size: 2000,
      }),
    ];
    const update: ContentUpdate = {
      path: 'mods/z.jar',
      projectId: 'proj-z',
      fromVersionId: 'ver-z1',
      toVersionId: 'ver-z2',
      toNumber: '2.0',
    };
    const ctx = emptyCtx({ updatesByPath: new Map([[update.path, update]]) });

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'all', sort: 'default' }).map(
        (i) => i.title,
      ),
    ).toEqual(['Zeta', 'Alpha', 'Mid']);

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'all', sort: 'name' }).map(
        (i) => i.title,
      ),
    ).toEqual(['Alpha', 'Mid', 'Zeta']);

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'all', sort: 'size' }).map(
        (i) => i.title,
      ),
    ).toEqual(['Alpha', 'Mid', 'Zeta']);

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'all', sort: 'disabledFirst' }).map(
        (i) => i.title,
      ),
    ).toEqual(['Mid', 'Alpha', 'Zeta']);

    expect(
      filterAndSortContent(items, ctx, { query: '', filter: 'all', sort: 'updatesFirst' }).map(
        (i) => i.title,
      ),
    ).toEqual(['Zeta', 'Alpha', 'Mid']);
  });
});
