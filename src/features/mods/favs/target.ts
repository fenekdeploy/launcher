import type { FavWait, InstanceSummary } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { gameVersionName } from '../../../lib/format';

/** The installation as the favourites name it: `1.21.1 Fabric`, `26.4 Snapshot 10`. */
export function targetOf(instance: InstanceSummary): string {
  const names = strings.mods.loaderNames as Record<string, string | undefined>;
  const loader = instance.loader?.kind;
  const game = gameVersionName(instance.versionId);
  if (loader === undefined) return game;
  return `${game} ${names[loader] ?? loader}`;
}

/** What a version is waited for (stage 4), named the same way. */
export function targetOfWait(wait: { game: string; loader: string }): string {
  const names = strings.loaders.names as Record<string, string | undefined>;
  const game = gameVersionName(wait.game);
  if (wait.loader === '') return game;
  return `${game} ${names[wait.loader] ?? wait.loader}`;
}

/** The wait an installation would make for a project. */
export function waitFor(project: string, instance: InstanceSummary): FavWait {
  return { project, game: instance.versionId, loader: instance.loader?.kind ?? '' };
}

/** Whether a wait is for this installation's game version and loader. */
export function waitsHere(wait: FavWait, instance: InstanceSummary | null): boolean {
  return (
    instance !== null &&
    wait.game === instance.versionId &&
    wait.loader === (instance.loader?.kind ?? '')
  );
}

/** Whether two waits are the same one. */
export function sameWait(a: FavWait, b: FavWait): boolean {
  return a.project === b.project && a.game === b.game && a.loader === b.loader;
}
