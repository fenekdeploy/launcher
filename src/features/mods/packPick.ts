import type { ModsPackItem } from '../../lib/contracts';

/**
 * The player's pick of a pack's files before it goes in ("Pack mods"): which
 * are unticked, kept by path. The catalog's `requires` (projects of the same pack a
 * file needs) guard it: ticking a file ticks what it needs, and unticking one that a
 * ticked file needs asks first.
 */
export interface PackPick {
  items: readonly ModsPackItem[];
  /** Paths the player unticked. */
  off: ReadonlySet<string>;
}

/** The pick a pack starts with: what its author marked optional is unticked. */
export function startPick(items: readonly ModsPackItem[]): PackPick {
  return { items, off: new Set(items.filter((i) => i.optional).map((i) => i.path)) };
}

/** Each project's files in the pack. */
function filesOf(items: readonly ModsPackItem[]): Map<string, string[]> {
  const files = new Map<string, string[]>();
  for (const item of items) {
    if (item.projectId === null) continue;
    const list = files.get(item.projectId) ?? [];
    list.push(item.path);
    files.set(item.projectId, list);
  }
  return files;
}

/** Files whose projects are libraries other mods need: shown folded. */
export function libraries(items: readonly ModsPackItem[]): Set<string> {
  return new Set(items.filter((i) => i.library).map((i) => i.path));
}

/** The ticked files that need this one, directly or through others. */
export function neededBy(pick: PackPick, path: string): ModsPackItem[] {
  const byPath = new Map(pick.items.map((i) => [i.path, i]));
  const found = new Map<string, ModsPackItem>();
  const look = [path];
  for (let next = look.pop(); next !== undefined; next = look.pop()) {
    const project = byPath.get(next)?.projectId ?? null;
    if (project === null) continue;
    for (const item of pick.items) {
      if (
        item.path !== path &&
        !pick.off.has(item.path) &&
        !found.has(item.path) &&
        item.requires.includes(project)
      ) {
        found.set(item.path, item);
        look.push(item.path);
      }
    }
  }
  return [...found.values()];
}

/** Ticks a file and everything it needs. */
export function tick(pick: PackPick, path: string): PackPick {
  const byPath = new Map(pick.items.map((i) => [i.path, i]));
  const files = filesOf(pick.items);
  const off = new Set(pick.off);
  const look = [path];
  for (let next = look.pop(); next !== undefined; next = look.pop()) {
    if (!off.delete(next) && next !== path) continue;
    for (const project of byPath.get(next)?.requires ?? []) {
      for (const needed of files.get(project) ?? []) {
        if (off.has(needed)) look.push(needed);
      }
    }
  }
  return { ...pick, off };
}

/** Unticks a file, and with `alsoNeeding` the ticked files that need it. */
export function untick(pick: PackPick, path: string, alsoNeeding: boolean): PackPick {
  const off = new Set(pick.off);
  off.add(path);
  if (alsoNeeding) for (const item of neededBy(pick, path)) off.add(item.path);
  return { ...pick, off };
}

/** How many files are ticked. */
export function ticked(pick: PackPick): number {
  return pick.items.length - pick.off.size;
}

/** The paths to send as unticked: only files of the pack. */
export function unticked(pick: PackPick): string[] {
  const listed = new Set(pick.items.map((i) => i.path));
  return [...pick.off].filter((p) => listed.has(p)).sort();
}
