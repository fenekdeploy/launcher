import type { StatusTone } from '../../components/StatusBadge';
import type {
  ModsProject,
  ModsTrailer,
  InstanceSummary,
  LoaderKind,
  ModsImportRequest,
  ModsKind,
  ModsSetProblem,
  ModsVersion,
} from '../../lib/contracts';
import { isolate, language, numberLocale, strings } from '../../lib/strings';
import { gameVersionName } from '../../lib/format';

/** Where pictures of the catalog come from; nothing else is drawn. The site's
 * demo (site/demo) draws the copies its build put on the site; only its build sets this
 * (a `define`, never the environment). */
export const PICTURE_ORIGIN = import.meta.env.DEMO_PICTURE_ORIGIN ?? 'https://files-mods.lapi.sh/';

/** A picture address the interface may draw. */
export function ourPicture(url: string | null | undefined): string | null {
  return typeof url === 'string' && url.startsWith(PICTURE_ORIGIN) ? url : null;
}

/** `12K`, `3.4M` in the interface language. */
export function compact(count: number): string {
  return new Intl.NumberFormat(numberLocale(), {
    notation: 'compact',
    maximumFractionDigits: 1,
  }).format(count);
}

/** A date from Unix seconds. */
export function dateOf(seconds: number): string {
  return new Date(seconds * 1000).toLocaleDateString(numberLocale());
}

/** The rule the core checks a game version by (`game_version` in src-tauri/src/mods/mod.rs); empty is any. */
export function validGame(text: string): boolean {
  return text.length <= 40 && /^[A-Za-z0-9._+ -]*$/.test(text);
}

/** The loaders a kind of project is filtered by. */
export function loadersFor(kind: ModsKind): readonly string[] {
  switch (kind) {
    case 'mod':
    case 'modpack':
      return ['fabric', 'quilt', 'forge', 'neoforge'];
    case 'shader':
      return ['iris', 'optifine', 'canvas'];
    default:
      return [];
  }
}

/** The mod loaders the catalog filters by; the core refuses a search for any other
 * (`LOADERS` in src-tauri/src/mods/mod.rs). */
const CATALOG_MOD_LOADERS: ReadonlySet<string> = new Set([
  'fabric',
  'quilt',
  'legacy-fabric',
  'forge',
  'neoforge',
  'liteloader',
  'modloader',
]);

/** The loader a search for this kind starts with, for an installation: the catalog's
 * name for the mods it runs (Cleanroom runs Forge's), or none when the catalog has no
 * such filter (LabyMod, Ornithe, Babric). */
export function loaderOf(kind: ModsKind, instance: InstanceSummary | null): string {
  if (instance?.loader == null || kind !== 'mod') return '';
  return MOD_LOADERS[instance.loader.kind].find((l) => CATALOG_MOD_LOADERS.has(l)) ?? '';
}

/**
 * How a version goes into an installation: as its project's kind, except a
 * mod's data pack version (Terralith and the like publish both), which goes
 * into a world. The core decides the same.
 */
export function installKind(kind: ModsKind, version: ModsVersion): ModsKind {
  return kind === 'mod' &&
    version.loaders.length > 0 &&
    version.loaders.every((l) => l === 'datapack')
    ? 'datapack'
    : kind;
}

/** Kinds the launcher can put into an installation now. */
export function installable(kind: ModsKind): boolean {
  return (
    kind === 'mod' ||
    kind === 'resourcepack' ||
    kind === 'shader' ||
    kind === 'datapack' ||
    kind === 'world'
  );
}

/**
 * Builds the default installation name for a modpack without duplicating the
 * pack title when a CurseForge version string already starts with it, and
 * stripping trailing archive extensions (`.zip`, `.mrpack`).
 */
export function defaultPackName(
  title: string,
  versionNumber: string,
  share: string | null,
  maxLength = 64,
): string {
  const cleanTitle = title.trim();
  if (share !== null) return cleanTitle.slice(0, maxLength);
  const cleanVersion = versionNumber
    .trim()
    .replace(/\.(zip|mrpack)$/i, '')
    .trim();
  if (cleanVersion === '') return cleanTitle.slice(0, maxLength);
  const lowerTitle = cleanTitle.toLowerCase();
  const lowerVersion = cleanVersion.toLowerCase();
  const startsWithTitle =
    cleanTitle !== '' &&
    lowerVersion.startsWith(lowerTitle) &&
    (lowerVersion.length === lowerTitle.length ||
      /^[\s\-_./([:]/.test(cleanVersion.slice(cleanTitle.length)));
  return (startsWithTitle ? cleanVersion : `${cleanTitle} ${cleanVersion}`)
    .trim()
    .slice(0, maxLength);
}

/** The mods' loaders an installation's loader runs (Quilt runs Fabric's too; Legacy Fabric
 * runs only mods made for it). */
const MOD_LOADERS: Record<LoaderKind, readonly string[]> = {
  fabric: ['fabric'],
  quilt: ['quilt', 'fabric'],
  legacyfabric: ['legacy-fabric'],
  forge: ['forge'],
  neoforge: ['neoforge'],
  optifine: [],
  liteloader: ['liteloader'],
  cleanroom: ['cleanroom', 'forge'],
  // Ornithe runs mods made for its mappings, with either loader.
  ornithe: ['ornithe'],
  ornithequilt: ['ornithe'],
  // Babric runs mods made for its own mappings of Beta 1.7.3.
  babric: ['babric'],
  // ModLoader's mods are zips or jars for it alone.
  modloader: ['modloader'],
  // lwjgl3ify runs Forge's 1.7.10 mods.
  lwjgl3ify: ['forge'],
  // LabyMod takes its own addons, which it installs in the game.
  labymod: [],
};

/** Whether an installation runs mods made for `loader`, as the catalog names it. */
export function runsModsOf(instance: InstanceSummary, loader: string): boolean {
  return instance.loader !== null && MOD_LOADERS[instance.loader.kind].includes(loader);
}

/** At most this many game versions are named in a reason. */
const GAMES_NAMED = 4;

/**
 * Why a version cannot be added to the installation, in the player's words;
 * `null` when it can. The launcher's core refuses the same (`misfit` in
 * src-tauri/src/mods/content.rs); a game version that does not match only
 * warns for kinds other than mods.
 */
export function cannotAdd(
  kind: ModsKind,
  version: ModsVersion,
  instance: InstanceSummary | null,
): string | null {
  const t = strings.mods.project.cannotAdd;
  if (instance === null) return t.noInstallation;
  if (version.files.some((f) => f.held)) return t.held;
  if (version.files.length === 0) return t.noFile;
  if (kind !== 'mod') return null;
  const name = instance.displayName;
  const loader = instance.loader?.kind;
  if (loader === undefined) return t.noLoader({ name });
  if (loader === 'optifine') return t.optifineOnly({ name });
  if (version.loaders.length === 0) return t.noLoaders;
  const names = strings.mods.loaderNames as Record<string, string | undefined>;
  if (!version.loaders.some((l) => MOD_LOADERS[loader].includes(l))) {
    return t.wrongLoader({
      loaders: version.loaders.map((l) => names[l] ?? l).join(', '),
      loader: names[loader] ?? loader,
      name,
    });
  }
  if (!version.games.includes(instance.versionId)) {
    const games = version.games.slice(0, GAMES_NAMED).map(gameVersionName).join(', ');
    return t.wrongGame({
      games: version.games.length > GAMES_NAMED ? `${games}…` : games,
      game: gameVersionName(instance.versionId),
      name,
    });
  }
  return null;
}

/** A modpack's archive: Modrinth's `.mrpack` or CurseForge's `.zip`. */
export function packArchive(name: string): boolean {
  const lower = name.toLowerCase();
  return lower.endsWith('.mrpack') || lower.endsWith('.zip');
}

const FAILURES = [
  'bad_input',
  'curseforge_file_link',
  'nothing_found',
  'not_found',
  'timeout',
  'too_big',
  'unsupported_kind',
] as const;

/** Why a request failed, in the player's words. */
export function failureText(error: string | null): string {
  const t = strings.mods.requests.failures;
  return (FAILURES as readonly (string | null)[]).includes(error)
    ? t[error as (typeof FAILURES)[number]]
    : t.other;
}

export function stateTone(state: ModsImportRequest['state']): StatusTone {
  return state === 'ready'
    ? 'success'
    : state === 'failed'
      ? 'danger'
      : state === 'choosing'
        ? 'warning'
        : 'neutral';
}

// Shared with every screen now; kept here for the mods screens' imports.
export { isolate };

/** A problem the mods' jars report, in words. */
/** The computers a mod's native libraries are for, joined for a sentence. */
export function pcOnlyNames(platforms: readonly string[]): string {
  const names = strings.mods.project.pcOnlyPlatforms as Record<string, string | undefined>;
  return new Intl.ListFormat(numberLocale(), { type: 'conjunction' }).format(
    platforms.map((p) => names[p] ?? p),
  );
}

/** High-precision static bytecode risks surfaced as a soft hint only on unverified versions. */
export function userFacingPhoneRisks(
  version: Pick<ModsVersion, 'phone' | 'pcOnly' | 'phoneFail' | 'phoneRisks' | 'nativeCompat'>,
): ('vulkan_only' | 'desktop_gui')[] {
  if (
    version.phone.length > 0 ||
    version.pcOnly.length > 0 ||
    version.nativeCompat === 'os_incompatible' ||
    (version.phoneFail?.length ?? 0) > 0
  ) {
    return [];
  }
  return (version.phoneRisks ?? []).filter(
    (risk): risk is 'vulkan_only' | 'desktop_gui' =>
      risk === 'vulkan_only' || risk === 'desktop_gui',
  );
}

/** High-precision bytecode risk words joined into a human-readable list. */
export function phoneRiskNames(risks: readonly ('vulkan_only' | 'desktop_gui')[]): string {
  const names = strings.mods.project.phoneRiskReasons;
  return new Intl.ListFormat(numberLocale(), { type: 'conjunction' }).format(
    risks.map((risk) => names[risk]),
  );
}

export function describeProblem(problem: ModsSetProblem): string {
  const t = strings.mods.problems;
  const names = t.names as Record<string, string | undefined>;
  const loaders = strings.mods.loaderNames as Record<string, string | undefined>;
  const mod = isolate(names[problem.id] ?? problem.id);
  const versions =
    problem.versions.length > 0 ? ` ${problem.versions.map(isolate).join(t.or)}` : '';
  const title = isolate(problem.titles[0] ?? '');
  const found = isolate(problem.found ?? '');
  switch (problem.kind) {
    case 'missing':
      return t.missing({ title, mod, versions });
    case 'wrong':
      return problem.from === null
        ? t.wrongHere({ title, mod, versions, found })
        : t.wrong({ title, mod, versions, found, from: isolate(problem.from) });
    case 'breaks':
      return problem.from === null
        ? t.breaksHere({ title, mod, found })
        : t.breaks({ title, from: isolate(problem.from) });
    case 'twice':
      return t.twice({ mod, files: problem.titles.map(isolate).join(', ') });
    case 'pc_only':
      return t.pcOnly({ title, platforms: pcOnlyNames(problem.versions) });
    case 'other_platform':
      return t.otherPlatform({ title, platforms: pcOnlyNames(problem.versions) });
    case 'other_loader': {
      const loader = problem.loader ?? '';
      return t.otherLoader({ title, loader: loaders[loader] ?? loader });
    }
    case 'known_broken': {
      const good = isolate(problem.versions[0] ?? '');
      if (problem.fix === 'older') return t.knownOlder({ title, found, good });
      if (problem.fix === 'newer') return t.knownNewer({ title, found, good });
      return t.knownOff({ title, found });
    }
  }
}

/** The catalog page of the launcher's own skins mod, by its address. */
export const LAUNCHER_MOD_PROJECT = 'fenek-skins';

/** Whether a jar's file name is the launcher's own skins mod, as the core names it. */
export function isLauncherMod(fileName: string): boolean {
  const lower = fileName.toLowerCase();
  return lower.startsWith('fenekskins-') && lower.endsWith('.jar') && !lower.includes('/');
}

/** The trailer the interface's language shows: its own, else the source language's. */
export function trailerOf(project: ModsProject): ModsTrailer | null {
  return inOurLanguage(project.trailers ?? []);
}

/** The long video review it shows, the same way. */
export function videoOf(project: ModsProject): ModsTrailer | null {
  return inOurLanguage(project.videos ?? []);
}

function inOurLanguage(list: readonly ModsTrailer[]): ModsTrailer | null {
  const lang = language().toLowerCase();
  const base = lang.split('-')[0];
  return (
    list.find((t) => t.lang.toLowerCase() === lang) ??
    list.find((t) => t.lang.toLowerCase() === base) ??
    list.find((t) => t.lang === 'en') ??
    null
  );
}
