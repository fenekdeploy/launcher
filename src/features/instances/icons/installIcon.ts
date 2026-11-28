import type { InstanceIcon, LoaderKind } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { ourPicture } from '../../mods/helpers';
import { INSTALL_ICONS, type InstallIconArt, type InstallIconKey } from './art';

/** What an installation's picture is drawn from. */
export interface IconSource {
  id: string;
  versionId: string;
  loader: { kind: LoaderKind } | null;
  icon: InstanceIcon | null;
  /** The catalog's icon of the modpack it was made from. */
  pack: string | null;
  /** That modpack's project in the catalog. */
  packProject: string | null;
  /** Its own picture as a `data:image/png` URL. */
  picture: string | null;
}

/** A picture to draw: an image, or a pixel picture on a ground (null: the theme's). */
export type IconLook =
  { kind: 'image'; src: string } | { kind: 'art'; key: InstallIconKey; ground: string | null };

/** The six grounds offered first; any other colour can be picked too. */
export const GROUNDS = ['#eef2ec', '#dcefe2', '#dde9f6', '#f4e7d2', '#f5e0e7', '#e7e2f4'] as const;

/** Natural blocks a vanilla installation gets one of, by its id. */
const NATURAL: readonly InstallIconKey[] = [
  'grass_block',
  'snowy_grass',
  'sand',
  'mycelium',
  'podzol',
  'crimson_nylium',
];

const BY_LOADER: Record<LoaderKind, InstallIconKey> = {
  forge: 'anvil',
  neoforge: 'anvil',
  fabric: 'spool',
  quilt: 'spool',
  legacyfabric: 'spool',
  optifine: 'ender_eye',
  liteloader: 'compass',
  cleanroom: 'anvil',
  ornithe: 'spool',
  ornithequilt: 'spool',
  babric: 'spool',
  modloader: 'compass',
  lwjgl3ify: 'anvil',
  labymod: 'pack_pvp',
};

export function isInstallIconKey(key: string): key is InstallIconKey {
  return Object.prototype.hasOwnProperty.call(INSTALL_ICONS, key);
}

/** A pixel picture's name; one drawn before its name was written shows its key. */
export function iconName(key: string): string {
  return (strings.installIcons.names as Record<string, string | undefined>)[key] ?? key;
}

export function artOf(key: InstallIconKey): InstallIconArt {
  return INSTALL_ICONS[key];
}

/** Every pixel picture, in the picker's order. */
export function installIconKeys(): InstallIconKey[] {
  return Object.keys(INSTALL_ICONS).filter(isInstallIconKey);
}

/** FNV-1a over the id: the same installation keeps its block in any list order. */
function hashOf(id: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < id.length; i += 1) {
    hash ^= id.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

/** Test versions: weekly snapshots, pre-releases and release candidates. */
function isTestVersion(version: string): boolean {
  return /^\d{2}w\d{2}[a-z~]$/i.test(version) || /-(pre|rc|snapshot)/i.test(version);
}

/** Classic, Indev, Alpha, Beta and releases before 1.8. */
function isOldVersion(version: string): boolean {
  if (/^(a|b|c|rd-|inf-|in-)/i.test(version)) return true;
  const release = /^1\.(\d+)/.exec(version);
  return release !== null && Number(release[1]) < 8;
}

/** The picture the launcher chooses itself from what the installation is. */
export function autoKey(source: Pick<IconSource, 'id' | 'versionId' | 'loader'>): InstallIconKey {
  if (source.loader !== null) return BY_LOADER[source.loader.kind];
  if (isTestVersion(source.versionId)) return 'amethyst';
  if (isOldVersion(source.versionId)) return 'cobblestone';
  return NATURAL[hashOf(source.id) % NATURAL.length] ?? 'grass_block';
}

/**
 * The installation's picture: its own, then the chosen pixel picture, then the
 * modpack's catalog icon, then the launcher's own choice. A pixel picture that is
 * no longer drawn falls back to the launcher's choice.
 */
export function lookOf(source: IconSource): IconLook {
  const icon = source.icon;
  if (icon?.kind === 'picture' && source.picture?.startsWith('data:image/png;base64,')) {
    return { kind: 'image', src: source.picture };
  }
  if (icon?.kind === 'art' && isInstallIconKey(icon.key)) {
    return { kind: 'art', key: icon.key, ground: icon.ground };
  }
  const pack = ourPicture(source.pack);
  if (pack !== null) return { kind: 'image', src: pack };
  return { kind: 'art', key: autoKey(source), ground: null };
}

/** One horizontal run of pixels of one colour, in grid units. */
export interface ArtRun {
  x: number;
  y: number;
  w: number;
  fill: string;
}

/** A pixel picture as runs; `.` is see-through, an unknown character is skipped. */
export function artRuns(art: InstallIconArt): ArtRun[] {
  const runs: ArtRun[] = [];
  art.rows.forEach((row, y) => {
    let x = 0;
    while (x < row.length) {
      const c = row[x] as string;
      let end = x + 1;
      while (end < row.length && row[end] === c) end += 1;
      const fill = art.palette[c];
      if (c !== '.' && fill !== undefined) runs.push({ x, y, w: end - x, fill });
      x = end;
    }
  });
  return runs;
}

/** One colour of a picture as a single path of its runs. */
export interface ArtLayer {
  fill: string;
  d: string;
}

const layers = new Map<InstallIconArt, ArtLayer[]>();

/** A pixel picture as one path per colour (a few elements, not hundreds of runs),
 * worked out once a picture. */
export function artLayers(art: InstallIconArt): ArtLayer[] {
  const known = layers.get(art);
  if (known !== undefined) return known;
  const paths = new Map<string, string[]>();
  for (const run of artRuns(art)) {
    const parts = paths.get(run.fill) ?? [];
    parts.push(`M${String(run.x)} ${String(run.y)}h${String(run.w)}v1h-${String(run.w)}z`);
    paths.set(run.fill, parts);
  }
  const made = [...paths].map(([fill, parts]) => ({ fill, d: parts.join('') }));
  layers.set(art, made);
  return made;
}
