// Links from the website into the launcher. The core reads `fenek://` links
// (src-tauri/src/site_link.rs); here the interface checks what it takes from the core
// once more, and reads a page address of the site pasted into a search field.
import type { CoreSiteLink, CrashAction, FenekWay, ModsKind, SiteLink } from './contracts';
import { sharedServerOf, type SharedServer } from './serverShare';
import { SITE_LANG_PATHS, sitePageUrl } from './sitePage';

/** A catalog slug as the site writes it (site/src/catalog.ts `SLUG`). */
const SLUG = /^[a-z0-9][a-z0-9_-]{0,63}$/;

/** The site's address part for each kind (site/src/catalog.ts `KIND_PATH`). */
const KIND_OF_PATH: Readonly<Record<string, ModsKind>> = {
  mod: 'mod',
  modpack: 'modpack',
  resourcepack: 'resourcepack',
  shader: 'shader',
  datapack: 'datapack',
  map: 'world',
};

const KINDS: readonly ModsKind[] = Object.values(KIND_OF_PATH);

/** The site's hosts whose page addresses open in the launcher. */
const HOSTS = new Set(['fenek.to', 'www.fenek.to']);

/** The site's languages: the first part of a page address, except for the source language, whose
 * pages are at the root (`/en/` in an older address). */
const LANGS = SITE_LANG_PATHS;

/** Longer text is not read as an address. */
const MAX_TEXT = 300;

type RawSiteLink = Partial<Record<keyof CoreSiteLink, unknown>>;

function asRawSiteLink(value: unknown): RawSiteLink | null {
  return value !== null && typeof value === 'object' ? value : null;
}

/** Whether a value from the core is a link the interface opens. */
export function isSiteLink(value: unknown): value is SiteLink {
  const raw = asRawSiteLink(value);
  if (raw === null) return false;
  return (
    typeof raw.kind === 'string' &&
    (KINDS as readonly string[]).includes(raw.kind) &&
    typeof raw.slug === 'string' &&
    SLUG.test(raw.slug)
  );
}

/** The server a link from the core opens (`fenek://server/<number>`), or null.
 * A link to play on a catalog server (`fenek://play/<number>`) opens its
 * card too, where Play offers its builds. */
export function serverLinkOf(value: unknown): SharedServer | null {
  const raw = asRawSiteLink(value);
  if (raw === null || typeof raw.slug !== 'string') return null;
  if (raw.kind === 'server') return sharedServerOf(raw.slug);
  const server = raw.kind === 'play' ? sharedServerOf(raw.slug) : null;
  return server?.kind === 'listing' ? server : null;
}

/** What a link to play on a catalog server asks (`fenek://play/<n>[/<b>]?from=`). */
export interface PlayLink {
  /** The catalog server's number. */
  server: string;
  /** The build's number on its card; null for the main one. */
  build: number | null;
  /** Where it was put, for the server's owners: a word of the list, else `link`. */
  from: string;
}

/** The play a link from the core asks, or null. */
export function playLinkOf(value: unknown): PlayLink | null {
  const raw = asRawSiteLink(value);
  if (raw === null || raw.kind !== 'play' || typeof raw.slug !== 'string') return null;
  const server = sharedServerOf(raw.slug);
  if (server?.kind !== 'listing') return null;
  const build =
    typeof raw.build === 'number' && Number.isInteger(raw.build) && raw.build >= 1 && raw.build <= 4
      ? raw.build
      : null;
  return {
    server: server.id,
    build,
    from: typeof raw.from === 'string' && /^[a-z]{1,16}$/.test(raw.from) ? raw.from : 'link',
  };
}

/** An installation's id as the core makes it: a lowercase hyphenated UUID. */
const INSTANCE_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** What an installation's link asks: a shortcut's or a Steam tile's. */
export interface InstanceLink {
  instanceId: string;
  /** Start its game: the core says so only for its own shortcut or a tile. */
  start: boolean;
  /** Turn "Smooth play" on before it starts. */
  smooth: boolean;
  from: 'shortcut' | 'steam';
}

/** The installation a link from the core opens or starts (`fenek://instance/<id>`,
 * `--instance <id>`), or null. */
export function instanceLinkOf(value: unknown): InstanceLink | null {
  const raw = asRawSiteLink(value);
  if (
    raw === null ||
    raw.kind !== 'instance' ||
    typeof raw.slug !== 'string' ||
    !INSTANCE_ID.test(raw.slug)
  ) {
    return null;
  }
  return {
    instanceId: raw.slug,
    start: raw.start === true,
    smooth: raw.smooth === true,
    from: raw.from === 'steam' ? 'steam' : 'shortcut',
  };
}

/** What the player asked for in the uninstaller (src-tauri/src/uninstall_help.rs):
 * the last crash with a fix to press or none, Fenek's chat, or a place to show. */
export type HelpLink =
  | { what: 'crash'; runId: string; instanceId: string; fix: CrashAction | null }
  | { what: 'fenek' }
  | { what: 'way'; way: FenekWay };

/** The help a link from the core asks for, or null. The way itself was checked by the
 * core, which keeps only steps that open things. */
export function helpLinkOf(value: unknown): HelpLink | null {
  const raw = asRawSiteLink(value);
  if (raw === null || raw.kind !== 'help') return null;
  const { crash } = raw as Partial<CoreSiteLink>;
  if (crash !== undefined)
    return {
      what: 'crash',
      runId: crash.runId,
      instanceId: crash.instanceId,
      fix: crash.fix ?? null,
    };
  if (raw.slug === 'fenek') return { what: 'fenek' };
  const { way } = raw as Partial<CoreSiteLink>;
  return way === undefined ? null : { what: 'way', way };
}

/** The screens a help guide on the site opens (`fenek://open/<screen>`,
 * src-tauri/src/site_link.rs SCREENS). */
export const OPEN_SCREENS = [
  'installations',
  'new-installation',
  'installation-settings',
  'mods',
  'accounts',
  'worlds',
  'skins',
  'servers',
  'friends',
  'settings',
  'settings-feed',
  'settings-privacy',
  'settings-voice',
  'themes',
  'earn',
  'backups',
  // The big screen, and the launcher's own Steam tile.
  'big-screen',
] as const;
export type OpenScreen = (typeof OPEN_SCREENS)[number];

/** The screen a link from the core opens (`fenek://open/<screen>`), or null. */
export function openScreenOf(value: unknown): OpenScreen | null {
  if (value === null || typeof value !== 'object') return null;
  const { kind, slug } = value as { kind?: unknown; slug?: unknown };
  if (kind !== 'open' || typeof slug !== 'string') return null;
  return OPEN_SCREENS.find((screen) => screen === slug) ?? null;
}

/** A game version's id as the core passes it (`fenek://version/<id>`, site_link.rs
 * `version_id`). */
const VERSION_ID = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;

/** The game version a link from the core asks the new-installation form to choose, or
 * null. The form picks it only when the version list has it. */
export function versionLinkOf(value: unknown): string | null {
  if (value === null || typeof value !== 'object') return null;
  const { kind, slug } = value as { kind?: unknown; slug?: unknown };
  return kind === 'version' && typeof slug === 'string' && VERSION_ID.test(slug) ? slug : null;
}

/** A pack's code as the core passes it (`mods::share`): eight symbols, no 0/O, 1/I/L. */
export const SHARE_CODE = /^[2-9A-HJKMNP-Z]{8}$/;

/** The code a link from the core opens (`fenek://share/<code>`), or null. */
export function shareLinkOf(value: unknown): string | null {
  if (value === null || typeof value !== 'object') return null;
  const { kind, slug } = value as { kind?: unknown; slug?: unknown };
  return kind === 'share' && typeof slug === 'string' && SHARE_CODE.test(slug) ? slug : null;
}

/** The Studio mod whose filming world a link from the core makes (`fenek://film/<slug>`),
 *or null. */
export function filmLinkOf(value: unknown): string | null {
  const raw = asRawSiteLink(value);
  return raw !== null && raw.kind === 'film' && typeof raw.slug === 'string' && SLUG.test(raw.slug)
    ? raw.slug
    : null;
}

/** A friend's invite as the core passes it (`friends::invite`). */
const INVITE_CODE = /^[2-9a-hjkmnp-z]{8}$/;

/** The code of the invite a link from the core opens (`fenek://invite/<code>`), or null. */
export function inviteLinkOf(value: unknown): string | null {
  const raw = asRawSiteLink(value);
  return raw !== null &&
    raw.kind === 'invite' &&
    typeof raw.slug === 'string' &&
    INVITE_CODE.test(raw.slug)
    ? raw.slug
    : null;
}

/** A code as the player types or pastes it, as kept; null for anything else. */
export function readShareCode(text: string): string | null {
  const trimmed = text.trim();
  if (trimmed.length > 120) return null;
  let slug = /^fenek:\/\/share\/([^/]+)\/?$/i.exec(trimmed)?.[1] ?? null;
  if (slug === null && trimmed.includes('/')) {
    const parts = sitePathOf(trimmed);
    slug = parts?.[2] === 'share' ? (parts[3] ?? null) : null;
  }
  const code = (slug ?? trimmed).replace(/[\s-]/g, '').toUpperCase();
  return SHARE_CODE.test(code) ? code : null;
}

/** The site's page of a code (`/share/{code}/`, under `/<tag>/` in the other
 * languages), which a friend without the launcher can open too; in the interface's
 * language when the site has it. */
export function sharePageOf(code: string, lang: string): string {
  return sitePageUrl(lang, `share/${shownShareCode(code)}`);
}

/** A code as the player sees it: `K7QM-3XRP`. */
export function shownShareCode(code: string): string {
  return `${code.slice(0, 4)}-${code.slice(4)}`;
}

function linkOf(path: string, slug: string | undefined): SiteLink | null {
  const kind = Object.hasOwn(KIND_OF_PATH, path) ? KIND_OF_PATH[path] : undefined;
  if (kind === undefined || slug === undefined || !SLUG.test(slug)) return null;
  return { kind, slug };
}

/**
 * A project page of the site pasted or typed into a search field: its address
 * (`https://fenek.to/<tag>/mod/sodium-extra/`, `fenek.to/mod/sodium-extra` in the source language, also
 * without `https://` or the closing slash, with a `#part` or a `?query`), or the
 * launcher's own link
 * (`fenek://mod/sodium-extra`). Null for anything else, which is searched as words.
 */
export function siteLinkOf(text: string): SiteLink | null {
  const trimmed = text.trim();
  if (trimmed.length === 0 || trimmed.length > MAX_TEXT || /\s/.test(trimmed)) return null;
  const own = /^fenek:\/\/([a-z]+)\/([^/]+)\/?$/i.exec(trimmed);
  if (own !== null) return linkOf(own[1] ?? '', own[2]);
  const parts = sitePathOf(trimmed);
  return parts === null ? null : linkOf(parts[2] ?? '', parts[3]);
}

/** The path of a page of the site, `['', lang, kind, slug]` (the source language when the address
 * has no language); null for any other address. */
function sitePathOf(trimmed: string): string[] | null {
  let url: URL;
  try {
    url = new URL(/^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`);
  } catch {
    return null;
  }
  if (
    (url.protocol !== 'https:' && url.protocol !== 'http:') ||
    url.username !== '' ||
    url.password !== '' ||
    url.port !== '' ||
    !HOSTS.has(url.hostname)
  ) {
    return null;
  }
  const parts = url.pathname.replace(/\/$/, '').split('/');
  // A project with no page of its own opens in the site's search (`/search/?open=mod/x`).
  const open = url.searchParams.get('open');
  if (open !== null && parts.at(-1) === 'search' && (parts.length === 2 || parts.length === 3)) {
    const lang = parts.length === 3 ? (parts[1] ?? '') : 'en';
    const [kind, slug, ...rest] = open.split('/');
    if (!LANGS.has(lang) || rest.length > 0) return null;
    return ['', lang, kind ?? '', slug ?? ''];
  }
  if (parts.length === 3 && parts[0] === '' && !LANGS.has(parts[1] ?? '')) {
    parts.splice(1, 0, 'en');
  }
  if (parts.length !== 4 || parts[0] !== '' || !LANGS.has(parts[1] ?? '')) return null;
  return parts;
}
