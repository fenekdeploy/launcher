// The game versions the catalog's version field offers, and how typing narrows them.
import { ipc } from '../../lib/ipc';

/** Game versions offered at most while nothing is typed; typing finds the rest. */
const MAX_SHOWN = 200;

/** Release versions of the game, newest first, asked once a run. */
let releases: Promise<string[]> | null = null;

export function knownReleases(): Promise<string[]> {
  releases ??= ipc
    .listSupportedVersions(false)
    .then((catalog) =>
      catalog.versions
        .filter((version) => version.versionType === 'release' && version.special == null)
        .map((version) => version.id),
    )
    .catch(() => {
      // Offline or not answered: typing still works, and the list is asked again.
      releases = null;
      return [];
    });
  return releases;
}

/** For tests: the next run asks for the list again. */
export function forgetReleases() {
  releases = null;
}

/** Versions matching what is typed: those starting with it first, then those holding it. */
export function versionsMatching(versions: readonly string[], typed: string): string[] {
  const text = typed.trim().toLowerCase();
  if (text === '') return versions.slice(0, MAX_SHOWN);
  const starts = versions.filter((version) => version.toLowerCase().startsWith(text));
  const holds = versions.filter(
    (version) => !version.toLowerCase().startsWith(text) && version.toLowerCase().includes(text),
  );
  return [...starts, ...holds].slice(0, MAX_SHOWN);
}
