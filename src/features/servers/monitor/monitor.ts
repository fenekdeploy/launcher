import type { IconName } from '../../../components/Icon';
import type {
  MonitorCategoryKey,
  MonitorCheck,
  MonitorForm,
  MonitorHour,
  MonitorQuery,
  MonitorServer,
  ServerTag,
} from '../../../lib/contracts';
import { LANGUAGES, numberLocale } from '../../../lib/strings';

/** The menu in its order, each with its picture; the same keys as the core's. */
export const CATEGORIES: readonly { key: MonitorCategoryKey; icon: IconName }[] = [
  { key: 'all', icon: 'server' },
  { key: 'minigames', icon: 'gamepad' },
  { key: 'survival', icon: 'tent' },
  { key: 'pvp', icon: 'sword' },
  { key: 'skyblock', icon: 'island' },
  { key: 'bedwars', icon: 'castle' },
  { key: 'rpg', icon: 'map' },
  { key: 'lifesteal', icon: 'heart' },
  { key: 'anarchy', icon: 'flame' },
  { key: 'prison', icon: 'boxes' },
  { key: 'creative', icon: 'palette' },
  { key: 'modded', icon: 'wrench' },
  { key: 'economy', icon: 'coins' },
];

export const SORTS = ['online', 'votes', 'new', 'uptime'] as const;
export const LANGS: readonly string[] = LANGUAGES.map((l) => l.tag);
/** Languages a server takes at most; the core's MAX_LANGS. */
export const MAX_LANGS = 8;
/** The search box takes at most this many characters; the core's MAX_SEARCH. */
export const SEARCH_MAX_LENGTH = 64;
/** Servers on a page; the core's PER_PAGE. */
export const PER_PAGE = 30;

export const FIRST_QUERY: MonitorQuery = {
  category: 'all',
  version: '',
  lang: '',
  licensed: null,
  online: false,
  verified: false,
  search: '',
  sort: 'online',
  page: 1,
};

/** The query is narrowed by something the player can reset. */
export function narrowed(query: MonitorQuery): boolean {
  return (
    query.version !== '' ||
    query.lang !== '' ||
    query.licensed !== null ||
    query.online ||
    query.verified ||
    query.search.trim() !== ''
  );
}

/** The page numbers to show: the first, the last, and two around the current one;
 * null is a gap. */
export function pageNumbers(page: number, pages: number): (number | null)[] {
  const shown = new Set([1, pages, page - 1, page, page + 1].filter((n) => n >= 1 && n <= pages));
  const sorted = [...shown].sort((a, b) => a - b);
  const out: (number | null)[] = [];
  sorted.forEach((n, index) => {
    const before = sorted[index - 1];
    if (before !== undefined && n - before > 1) out.push(null);
    out.push(n);
  });
  return out;
}

/** The releases a server lets in, as one range. */
export function rangeOf(server: MonitorServer): { from: string; to: string } | string {
  return server.oldest === server.newest
    ? server.newest
    : { from: server.oldest, to: server.newest };
}

/** The line of a day of players: x and y from 0 to 1 per hour that answered, null where
 * the server did not answer. */
export function sparkline(hours: readonly MonitorHour[]): {
  points: ({ x: number; y: number } | null)[];
  min: number;
  max: number;
} {
  const counts = hours.map((hour) => (hour.up ? (hour.online ?? 0) : null));
  const known = counts.filter((count): count is number => count !== null);
  const min = known.length === 0 ? 0 : Math.min(...known);
  const max = known.length === 0 ? 0 : Math.max(...known);
  const span = max - min;
  const last = Math.max(1, hours.length - 1);
  return {
    points: counts.map((count, index) =>
      count === null ? null : { x: index / last, y: span === 0 ? 0.5 : (count - min) / span },
    ),
    min,
    max,
  };
}

const VERSION_KEY = 'monitor.version.';

/** The version this player picked for a server before, if the server still lets it in. */
export function rememberedVersion(id: string, versions: readonly string[]): string | null {
  try {
    const kept = window.localStorage.getItem(VERSION_KEY + id);
    if (kept !== null && versions.includes(kept)) return kept;
  } catch {
    // Storage may be unavailable; the newest version is played.
  }
  return null;
}

export function rememberVersion(id: string, version: string, newest: string) {
  try {
    if (version === newest) window.localStorage.removeItem(VERSION_KEY + id);
    else window.localStorage.setItem(VERSION_KEY + id, version);
  } catch {
    // Not remembered: the next start offers the newest version.
  }
}

/** What a server can be about; the core's `TAGS`, in its order. */
export const TAG_KEYS: readonly ServerTag[] = [
  'survival',
  'minigames',
  'skyblock',
  'bedwars',
  'skywars',
  'pvp',
  'rpg',
  'quests',
  'creative',
  'factions',
  'prison',
  'anarchy',
  'smp',
  'lifesteal',
  'parkour',
  'economy',
  'roleplay',
  'modded',
  'vanilla',
  'hardcore',
];
/** The picture of each tag on the chips a player picks from. */
export const TAG_ICONS: Readonly<Record<ServerTag, IconName>> = {
  survival: 'tent',
  minigames: 'gamepad',
  skyblock: 'island',
  bedwars: 'castle',
  skywars: 'cloud',
  pvp: 'sword',
  rpg: 'map',
  quests: 'compass',
  creative: 'palette',
  factions: 'shield',
  prison: 'boxes',
  anarchy: 'flame',
  smp: 'users',
  lifesteal: 'heart',
  parkour: 'jump',
  economy: 'coins',
  roleplay: 'chat',
  modded: 'wrench',
  vanilla: 'cube',
  hardcore: 'mountains',
};

/**
 * The newest release that speaks a protocol, as mc-status' table has them; for the
 * versions a check fills in. 767 (1.21.1) is the protocol the check itself asks in, and
 * servers that take many versions repeat it, so it tells nothing.
 */
const PROTOCOL_RELEASES: Readonly<Record<number, string>> = {
  777: '26.3',
  774: '1.21.11',
  773: '1.21.10',
  772: '1.21.8',
  771: '1.21.6',
  770: '1.21.5',
  769: '1.21.4',
  768: '1.21.3',
  766: '1.20.6',
  765: '1.20.4',
  764: '1.20.2',
  763: '1.20.1',
  762: '1.19.4',
  761: '1.19.3',
  760: '1.19.2',
  759: '1.19',
  758: '1.18.2',
  757: '1.18.1',
  756: '1.17.1',
  755: '1.17',
  754: '1.16.5',
  753: '1.16.3',
  751: '1.16.2',
  736: '1.16.1',
  735: '1.16',
  578: '1.15.2',
  498: '1.14.4',
  404: '1.13.2',
  340: '1.12.2',
  316: '1.11.2',
  210: '1.10.2',
  110: '1.9.4',
  47: '1.8.9',
  5: '1.7.10',
};

/** The release a server's answer names, when the release list has it; null otherwise. */
export function releaseOf(protocol: number | null, releases: readonly string[]): string | null {
  if (protocol === null) return null;
  const release = PROTOCOL_RELEASES[protocol];
  return release !== undefined && releases.includes(release) ? release : null;
}

/** The launcher looks for the code by itself: every 30 seconds for ten minutes, then
 * every two minutes, for an hour at most (the service takes 60 an hour). */
const MINUTE = 60_000;
export const AUTO_FAST = 30_000;
export const AUTO_SLOW = 2 * MINUTE;
export const AUTO_FAST_FOR = 10 * MINUTE;
export const AUTO_FOR = 60 * MINUTE;

/** Tags a server takes at most; the core's MAX_TAGS. */
export const MAX_TAGS = 3;
/** The service's limits of a name and a text; the core's MAX_NAME and MAX_TEXT. */
export const MAX_NAME = 40;
export const MAX_TEXT = 200;
export const MAX_LINES = 3;
/** What an address field takes at most; the core's limit. */
export const ADDRESS_MAX_LENGTH = 270;

export type Lang = (typeof LANGS)[number];

/** What the player writes about a server, as the form holds it. */
export interface Fields {
  name: string;
  text: string;
  from: string;
  to: string;
  langs: Lang[];
  tags: ServerTag[];
  modded: boolean;
}

/** The first problem of the fields, checked as the core checks them; null when none. */
export function fieldsProblem(
  fields: Fields,
  releases: readonly string[],
): 'name' | 'text' | 'from' | 'to' | 'langs' | 'tags' | null {
  const name = fields.name.trim();
  if (name.length === 0 || Array.from(name).length > MAX_NAME || invisible(name)) return 'name';
  const text = fields.text.trim();
  if (
    text.length === 0 ||
    Array.from(text).length > MAX_TEXT ||
    text.split('\n').length > MAX_LINES ||
    text.toLowerCase().includes('://') ||
    invisible(text.replaceAll('\n', ''))
  ) {
    return 'text';
  }
  if (fields.to === '') return 'to';
  if (fields.from === '') return 'from';
  // Releases come newest first: «from» may not be newer than «to».
  const from = releases.indexOf(fields.from);
  const to = releases.indexOf(fields.to);
  if (from !== -1 && to !== -1 && from < to) return 'from';
  if (fields.langs.length === 0 || fields.langs.length > MAX_LANGS) return 'langs';
  if (fields.tags.length > MAX_TAGS) return 'tags';
  return null;
}

/** Control characters and the invisible ones the core turns away. */
function invisible(text: string): boolean {
  // eslint-disable-next-line no-control-regex -- control characters are what is looked for
  return /[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/.test(text);
}

/** The host of an address, for the DNS record: without the port and brackets. */
export function hostOf(address: string): string {
  const given = address.trim();
  if (given.startsWith('['))
    return given.slice(1, given.indexOf(']') === -1 ? undefined : given.indexOf(']'));
  const colon = given.lastIndexOf(':');
  return colon === -1 ? given : given.slice(0, colon);
}

/** What changed between what was and what is now, for an edit. */
export function changesOf(was: Fields, now: Fields): MonitorForm {
  const form: MonitorForm = {};
  if (now.name.trim() !== was.name) form.name = now.name.trim();
  if (now.text.trim() !== was.text) form.text = now.text.trim();
  if (now.from !== was.from) form.from = now.from;
  if (now.to !== was.to) form.to = now.to;
  if ([...now.langs].sort().join() !== [...was.langs].sort().join()) form.langs = now.langs;
  if (now.tags.join() !== was.tags.join()) form.tags = now.tags;
  if (now.modded !== was.modded) form.modded = now.modded;
  return form;
}

/** The whole form, for a new server. */
export function formOf(fields: Fields): MonitorForm {
  return {
    name: fields.name.trim(),
    text: fields.text.trim(),
    from: fields.from,
    to: fields.to,
    langs: fields.langs,
    tags: fields.tags,
    modded: fields.modded,
  };
}

/** A day, or a day and time, in the interface's language. */
export function dateOf(seconds: number, time = false): string {
  return new Intl.DateTimeFormat(numberLocale(), {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    ...(time ? { hour: '2-digit', minute: '2-digit' } : {}),
  }).format(seconds * 1000);
}

/** What the card shows of the server besides what the owner writes. */
export interface PreviewServer {
  address: string;
  icon: string | null;
  banner: string | null;
  /** Null until it was asked. */
  up: boolean | null;
  online: number | null;
  max: number | null;
  licensed: boolean | null;
}

export const previewOfCheck = (address: string, check: MonitorCheck | null): PreviewServer => ({
  address: check?.address ?? address.trim(),
  icon: check?.iconData ?? null,
  banner: null,
  up: check?.up ?? null,
  online: check?.online ?? null,
  max: check?.max ?? null,
  licensed: check?.licensed ?? null,
});
