// The builds of a launcher's folder as the bring-in window lists them (ImportMany).
import type { InstanceSummary, ModsImportFound } from '../../lib/contracts';
import { strings } from '../../lib/strings';

/** Its name; the official launcher's latest release or snapshot by what it is. */
export function nameOf(found: ModsImportFound): string {
  if (found.name !== '' || found.preset === null) return found.name;
  const t = strings.mods.bringIn;
  return found.preset === 'release' ? t.latestRelease : t.latestSnapshot;
}

/** Where a build is in bringing in: not asked for, in the queue, copying, in, failed, stopped. */
export type RowState = 'idle' | 'waiting' | 'now' | 'done' | 'failed' | 'halt';

export interface Row {
  found: ModsImportFound;
  /** Checked to be brought in. */
  on: boolean;
  /** The Minecraft version it gets: the one found, or chosen. */
  game: string;
  /** An installation of this name and version is here already. */
  had: boolean;
  instance: InstanceSummary | null;
  state: RowState;
  error: string | null;
  /** How many of its mods, resource packs and shaders the catalog knows, once read. */
  catalog: { known: number; total: number } | null;
}

/** Two names as the same: in one Unicode form (macOS keeps names decomposed), case aside. */
export function sameName(a: string, b: string): boolean {
  const plain = (s: string) => s.normalize('NFC').trim().toLocaleLowerCase();
  return plain(a) === plain(b);
}

/**
 * The rows for what was read: those that need a version first, the ones here already unchecked,
 * and of builds that share one game folder only the first (the newest) checked, so its worlds are
 * not copied more than once.
 */
export function rowsOf(found: ModsImportFound[], existing: readonly InstanceSummary[]): Row[] {
  let sharedSeen = false;
  return found
    .map((f): Row => {
      const had = existing.some(
        (i) => sameName(i.displayName, nameOf(f)) && i.versionId === f.game,
      );
      const later = f.shared && sharedSeen;
      if (f.shared && !had) sharedSeen = true;
      return {
        found: { ...f, name: nameOf(f) },
        on: !had && !later,
        game: f.game ?? '',
        had,
        instance: null,
        state: 'idle',
        error: null,
        catalog: null,
      };
    })
    .sort((a, b) => Number(a.found.game !== null) - Number(b.found.game !== null));
}
