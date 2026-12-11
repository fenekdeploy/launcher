import type {
  ContentIdentified,
  ContentItem,
  ContentUpdate,
  ModsOwnMod,
} from '../../lib/contracts';

export const FOLDERS = ['mods', 'resourcepacks', 'shaderpacks', 'datapacks'] as const;
export type ContentFolder = (typeof FOLDERS)[number];

export type ContentFilter =
  | 'all'
  | 'enabled'
  | 'disabled'
  | 'updates'
  | 'pinned'
  | 'unused'
  | 'byHand'
  | `folder:${ContentFolder}`;

export type ContentSort = 'default' | 'name' | 'size' | 'disabledFirst' | 'updatesFirst';

export interface ContentFilterContext {
  updatesByPath: ReadonlyMap<string, ContentUpdate>;
  knownByPath: ReadonlyMap<string, ContentIdentified>;
  ownByPath: ReadonlyMap<string, ModsOwnMod>;
  unusedNow: ReadonlySet<string>;
}

export interface ContentFilterCounts {
  all: number;
  enabled: number;
  disabled: number;
  updates: number;
  pinned: number;
  unused: number;
  byHand: number;
  folders: Record<ContentFolder, number>;
}

/** A path as when the file is on: offers, pins and selection follow it across toggles. */
export function onPath(path: string): string {
  return path.endsWith('.disabled') ? path.slice(0, -'.disabled'.length) : path;
}

/** Whether the core allows pinning this file (`mods`, `resourcepacks`, `shaderpacks`, not directories). */
export function isPinnable(item: ContentItem): boolean {
  return !item.directory && item.folder !== 'datapacks';
}

/** Display title used for searching and sorting, matching the row's heading. */
export function contentDisplayTitle(
  item: ContentItem,
  known: ContentIdentified | undefined,
  own: ModsOwnMod | undefined,
): string {
  return item.title ?? known?.title ?? own?.name ?? item.name;
}

/** Normalizes a search query: trims, lowercases, and folds U+0451 to U+0435. */
export function normalizeContentQuery(text: string): string {
  return text.trim().toLocaleLowerCase().replaceAll('\u0451', '\u0435');
}

/** Counts every status and folder bucket for the filter selector. */
export function countContentFilters(
  items: readonly ContentItem[],
  ctx: ContentFilterContext,
): ContentFilterCounts {
  const folders: Record<ContentFolder, number> = {
    mods: 0,
    resourcepacks: 0,
    shaderpacks: 0,
    datapacks: 0,
  };
  let enabled = 0;
  let disabled = 0;
  let updates = 0;
  let pinned = 0;
  let unused = 0;
  let byHand = 0;

  for (const item of items) {
    folders[item.folder] += 1;
    if (item.enabled) enabled += 1;
    else disabled += 1;
    if (!item.pinned && ctx.updatesByPath.has(item.path)) updates += 1;
    if (item.pinned) pinned += 1;
    if (ctx.unusedNow.has(onPath(item.path))) unused += 1;
    if (!item.fromPack && item.projectId === null && item.launcherMod !== true) byHand += 1;
  }

  return {
    all: items.length,
    enabled,
    disabled,
    updates,
    pinned,
    unused,
    byHand,
    folders,
  };
}

/** Filters and sorts installed content items without mutating the input array. */
export function filterAndSortContent(
  items: readonly ContentItem[],
  ctx: ContentFilterContext,
  options: {
    query: string;
    filter: ContentFilter;
    sort: ContentSort;
  },
): ContentItem[] {
  const needle = normalizeContentQuery(options.query);
  const matched = items.filter((item) => {
    switch (options.filter) {
      case 'all':
        break;
      case 'enabled':
        if (!item.enabled) return false;
        break;
      case 'disabled':
        if (item.enabled) return false;
        break;
      case 'updates':
        if (item.pinned || !ctx.updatesByPath.has(item.path)) return false;
        break;
      case 'pinned':
        if (!item.pinned) return false;
        break;
      case 'unused':
        if (!ctx.unusedNow.has(onPath(item.path))) return false;
        break;
      case 'byHand':
        if (item.fromPack || item.projectId !== null || item.launcherMod === true) return false;
        break;
      default: {
        const folder = options.filter.slice('folder:'.length);
        if (item.folder !== folder) return false;
      }
    }
    if (needle === '') return true;
    const key = onPath(item.path);
    const known = ctx.knownByPath.get(key);
    const own = ctx.ownByPath.get(key);
    const title = contentDisplayTitle(item, known, own);
    const hay = normalizeContentQuery(
      [title, item.name, item.path, item.world, item.source ?? known?.source]
        .filter((part): part is string => part !== null && part !== undefined && part !== '')
        .join(' '),
    );
    return hay.includes(needle);
  });

  if (options.sort === 'default') return matched;

  const titleKey = (item: ContentItem) => {
    const key = onPath(item.path);
    return contentDisplayTitle(
      item,
      ctx.knownByPath.get(key),
      ctx.ownByPath.get(key),
    ).toLocaleLowerCase();
  };

  return [...matched].sort((a, b) => {
    if (options.sort === 'size') {
      if (b.size !== a.size) return b.size - a.size;
      return titleKey(a).localeCompare(titleKey(b));
    }
    if (options.sort === 'disabledFirst') {
      if (a.enabled !== b.enabled) return a.enabled ? 1 : -1;
      return titleKey(a).localeCompare(titleKey(b));
    }
    if (options.sort === 'updatesFirst') {
      const aHas = !a.pinned && ctx.updatesByPath.has(a.path) ? 0 : 1;
      const bHas = !b.pinned && ctx.updatesByPath.has(b.path) ? 0 : 1;
      if (aHas !== bHas) return aHas - bHas;
      return titleKey(a).localeCompare(titleKey(b));
    }
    return titleKey(a).localeCompare(titleKey(b));
  });
}
