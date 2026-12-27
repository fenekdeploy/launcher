import modloader from '../../../shared/modloader.json';
import type { LoaderChoice, LoaderKind } from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { strings } from '../../lib/strings';

/** Loaders in the order the picker offers them. */
export const LOADER_KINDS: LoaderKind[] = [
  'forge',
  'fabric',
  'quilt',
  'legacyfabric',
  'neoforge',
  'optifine',
  'liteloader',
  'cleanroom',
  'lwjgl3ify',
  'ornithe',
  'ornithequilt',
  'babric',
  'modloader',
  'labymod',
];

/** The new-installation page's pills, in their order: the plain game first. */
const ROW: readonly (LoaderKind | 'none')[] = [
  'none',
  'fabric',
  'quilt',
  'legacyfabric',
  'ornithe',
  'ornithequilt',
  'babric',
  'forge',
  'cleanroom',
  'neoforge',
  'liteloader',
  'modloader',
  'optifine',
  'labymod',
];

/** The one game version lwjgl3ify runs (`GAME` in `src-tauri/src/loader/lwjgl3ify.rs`). */
export const LWJGL3IFY_GAME = '1.7.10';

/** The one game version Cleanroom runs (`CLEANROOM_GAME` in `src-tauri/src/loader/meta.rs`). */
export const CLEANROOM_GAME = '1.12.2';

/** The loader that may take this one's place: Forge and Cleanroom trade places
 * on 1.12.2, running the same Forge mods, and Forge with and without lwjgl3ify on
 * 1.7.10. */
export function swapLoader(kind: LoaderKind, game: string): LoaderKind | null {
  if (game === LWJGL3IFY_GAME)
    return kind === 'forge' ? 'lwjgl3ify' : kind === 'lwjgl3ify' ? 'forge' : null;
  if (game !== CLEANROOM_GAME) return null;
  return kind === 'forge' ? 'cleanroom' : kind === 'cleanroom' ? 'forge' : null;
}

/** A release Legacy Fabric serves rather than Fabric: 1.3 to 1.13.2 (as
 * `legacy_fabric_game` in `src-tauri/src/loader/mod.rs`). */
export function legacyFabricGame(id: string): boolean {
  const match = /^1\.(\d+)(?:\.\d+)?$/.exec(id);
  if (match === null) return false;
  const minor = Number(match[1]);
  return minor >= 3 && minor <= 13;
}

/** The game versions LiteLoader has a pinned build for (`shared/liteloader.json`):
 *1.5.2 to 1.12.2. LiteLoader stopped in 2017, so the list does not grow. */
export const LITELOADER_GAMES: readonly string[] = [
  '1.12.2',
  '1.12.1',
  '1.12',
  '1.11.2',
  '1.11',
  '1.10.2',
  '1.10',
  '1.9.4',
  '1.9',
  '1.8.9',
  '1.8',
  '1.7.10',
  '1.7.2',
  '1.6.4',
  '1.6.2',
  '1.5.2',
];

/** Where LiteLoader runs next to Forge, from `mods/` (`with_forge` in
 * `src-tauri/src/loader/liteloader.rs`): Forge loads its tweaker there from 1.7.10 on. */
export function liteloaderWithForge(id: string): boolean {
  return LITELOADER_GAMES.includes(id) && !['1.7.2', '1.6.4', '1.6.2', '1.5.2'].includes(id);
}

/** The game versions ModLoader has a pinned build for (`shared/modloader.json`):
 * Alpha 1.1.2_01 to 1.6.2. ModLoader stopped in 2013, so the list does not grow. */
export const MODLOADER_GAMES: ReadonlySet<string> = new Set(modloader.builds.map((b) => b.game));

/** The game versions LabyMod has a reviewed build for. */
export const LABYMOD_GAMES: ReadonlySet<string> = new Set([
  '26.4.1',
  '26.4',
  '26.3',
  '26.2',
  '26.1.2',
  '26.1.1',
  '26.1',
  '1.21.11',
  '1.21.10',
  '1.21.8',
  '1.21.5',
  '1.21.4',
  '1.21.3',
  '1.21.1',
  '1.21',
  '1.20.6',
  '1.20.4',
  '1.20.1',
  '1.19.4',
  '1.18.2',
  '1.17.1',
  '1.16.5',
  '1.12.2',
  '1.8.9',
]);

/** Fabric's and Quilt's oldest builds are for the 1.14 snapshots of October 2018. */
const FABRIC_FROM = '2018-10-01';
/** NeoForge's first build is for 1.20.1 (June 2023). */
const NEOFORGE_FROM = '2023-06-01';
/** Mojang's "1.3", the first game in one jar: Quilt Loader cannot read the separate
 * client and server mappings Ornithe gives the games before it. */
const ORNITHE_QUILT_FROM = '2012-07-25';
/** The one game Babric runs on. */
const BABRIC_GAME = 'b1.7.3';

/**
 * The loaders the row offers for a game version: only those that have builds
 * for it at all. Before 1.14 Legacy Fabric stands in for Fabric and Quilt, and
 * NeoForge is only there from 1.20.1, LiteLoader only on its 16 versions, ModLoader
 * only on its own and Cleanroom only on 1.12.2. Ornithe is there before Fabric's first builds. Which builds
 * exist still comes from each loader's list; a version without a date (one of our own list) keeps the usual row.
 * The chosen loader always stays, so the row never loses its checked pill.
 */
export function loadersFor(
  version: { id: string; releaseTime: string | null } | undefined,
  chosen: LoaderKind | 'none',
  labymodGames?: ReadonlySet<string>,
): (LoaderKind | 'none')[] {
  const offered = (kind: LoaderKind | 'none'): boolean => {
    if (version === undefined)
      return (
        kind !== 'legacyfabric' &&
        kind !== 'liteloader' &&
        kind !== 'cleanroom' &&
        kind !== 'lwjgl3ify' &&
        kind !== 'ornithe' &&
        kind !== 'ornithequilt' &&
        kind !== 'babric' &&
        kind !== 'modloader' &&
        kind !== 'labymod'
      );
    const time = version.releaseTime;
    const old = legacyFabricGame(version.id);
    switch (kind) {
      case 'legacyfabric':
        return old;
      case 'liteloader':
        return LITELOADER_GAMES.includes(version.id);
      case 'cleanroom':
        return version.id === CLEANROOM_GAME;
      // lwjgl3ify is a switch under Forge on 1.7.10, not a pill of its own.
      case 'lwjgl3ify':
        return false;
      case 'fabric':
      case 'quilt':
        return !old && (time === null || time >= FABRIC_FROM);
      // Ornithe stands in for Fabric and Quilt before them: Alpha, Beta and
      // every version up to 1.13.2 and the first 1.14 snapshots; with Quilt, from 1.3.
      case 'ornithe':
        return time !== null && (old || time < FABRIC_FROM);
      case 'ornithequilt':
        return time !== null && time >= ORNITHE_QUILT_FROM && (old || time < FABRIC_FROM);
      // Babric is made for Beta 1.7.3 alone.
      case 'babric':
        return version.id === BABRIC_GAME;
      // ModLoader on the versions it has a build for.
      case 'modloader':
        return MODLOADER_GAMES.has(version.id);
      case 'labymod':
        return (labymodGames ?? LABYMOD_GAMES).has(version.id);
      case 'neoforge':
        return !old && (time === null || time >= NEOFORGE_FROM);
      default:
        return true;
    }
  };
  return ROW.filter((kind) => kind === chosen || offered(kind));
}

/** The loaders that run mods: OptiFine on its own runs none (LiteLoader runs `.litemod`s). */
export const MOD_LOADER_KINDS: LoaderKind[] = LOADER_KINDS.filter((kind) => kind !== 'optifine');

/**
 * A loader version as people call it: Forge's `1.21.1-52.1.0` is `52.1.0`,
 * OptiFine's `1.21.1_HD_U_J1` is `HD U J1`.
 */
export function loaderVersionLabel(loader: LoaderChoice, gameVersion: string): string {
  if (loader.kind === 'optifine') {
    // OptiFine writes 1.8 and 1.9 as 1.8.0 and 1.9.0.
    const prefix = [`${gameVersion}_`, `${gameVersion}.0_`].find((p) =>
      loader.version.startsWith(p),
    );
    return loader.version.slice(prefix?.length ?? 0).replaceAll('_', ' ');
  }
  const prefix = `${gameVersion}-`;
  return loader.version.startsWith(prefix) ? loader.version.slice(prefix.length) : loader.version;
}

/**
 * "Minecraft 1.21.1", or "Minecraft 1.21.1 · Fabric 0.16.14" with a loader;
 * "Minecraft 26.4 Pre-release 1" for a test version.
 */
export function gameLabel(instance: { versionId: string; loader: LoaderChoice | null }): string {
  const t = strings.loaders;
  const game = t.game({ version: gameVersionName(instance.versionId) });
  if (instance.loader === null) return game;
  return t.gameWithLoader({
    game,
    loader: t.names[instance.loader.kind],
    version: loaderVersionLabel(instance.loader, instance.versionId),
  });
}
