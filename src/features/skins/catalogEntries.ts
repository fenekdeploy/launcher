// The catalog in the Skins tab: every player's and imported skin or cape the
// moderators showed, to try on, wear or keep. The core checks the service's answers;
// these keep the screen safe from anything else.
import {
  CATALOG_CATEGORIES,
  type CatalogCategory,
  type CatalogEntry,
  type CatalogPage,
  type SentEntry,
  type SentState,
  type SkinKind,
  type SkinsProblem,
} from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { basedOnOf, charCount, isWornTexture, nameFromFile } from './closet';

/** Entries in a page of the service's, at most. */
const PAGE_MAX = 48;
/** The longest text the core passes on. */
const TEXT_CHARS = 80;
/** The longest search the service takes. */
export const CATALOG_QUERY_CHARS = 64;

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

const isText = (value: unknown): value is string =>
  typeof value === 'string' && value.trim() !== '' && charCount(value) <= TEXT_CHARS;

const isTextOrNull = (value: unknown): value is string | null => value === null || isText(value);

export function isCategory(value: unknown): value is CatalogCategory {
  return (CATALOG_CATEGORIES as readonly unknown[]).includes(value);
}

function isEntry(value: unknown, kind: SkinKind): value is CatalogEntry {
  if (!isRecord(value)) return false;
  return (
    typeof value.id === 'string' &&
    /^[0-9a-f]{12}$/.test(value.id) &&
    value.kind === kind &&
    isCategory(value.category) &&
    isText(value.title) &&
    isTextOrNull(value.author) &&
    isTextOrNull(value.credit) &&
    (value.license === null ||
      (typeof value.license === 'string' && /^[A-Za-z0-9.-]{1,24}$/.test(value.license))) &&
    isWornTexture(value.texture) &&
    basedOnOf(value.basedOn) !== undefined
  );
}

/** A page the core answered, or null for anything else; entries that do not read as
 * the core's are left out. */
export function catalogPageOf(value: unknown, kind: SkinKind): CatalogPage | null {
  if (!isRecord(value) || !Array.isArray(value.entries)) return null;
  const { total, more } = value;
  if (typeof total !== 'number' || !Number.isSafeInteger(total) || total < 0) return null;
  if (typeof more !== 'boolean') return null;
  return {
    entries: value.entries
      .slice(0, PAGE_MAX)
      .filter((e) => isEntry(e, kind))
      .map((e) => ({ ...e, basedOn: basedOnOf(e.basedOn) ?? null })),
    total,
    more,
  };
}

/** Who made it: the player who sent it, or the author its source names. */
export function catalogAuthor(entry: Pick<CatalogEntry, 'author' | 'credit'>): string | null {
  return entry.author ?? entry.credit;
}

/** A licence as people write it: `CC-BY-SA-3.0` → `CC BY-SA 3.0`. */
export function licenseName(license: string): string {
  return license.replace(/^CC-/, 'CC ').replace(/-(\d[\d.]*)$/, ' $1');
}

/** The name an entry is kept under in the wardrobe: its title, cut to the rule. */
export function catalogWardrobeName(entry: CatalogEntry): string {
  return nameFromFile(entry.title);
}

/** A search as the service takes it: trimmed, up to 64 characters. */
export function catalogSearch(text: string): string {
  return Array.from(text.trim()).slice(0, CATALOG_QUERY_CHARS).join('');
}

/** Sends the account keeps in the list, at most (the core's bound). */
const SENT_MAX = 200;

const SENT_STATES: readonly unknown[] = ['waiting', 'shown', 'refused', 'removed'];

function isSent(value: unknown): value is SentEntry {
  if (!isRecord(value)) return false;
  const skin = value.skin ?? null;
  const cape = value.cape ?? null;
  const pieces =
    value.kind === 'skin'
      ? skin !== null && cape === null
      : value.kind === 'cape'
        ? cape !== null && skin === null
        : value.kind === 'set' && skin !== null && cape !== null;
  return (
    pieces &&
    typeof value.id === 'string' &&
    /^[0-9a-f]{12}$/.test(value.id) &&
    isCategory(value.category) &&
    isText(value.title) &&
    typeof value.byNick === 'boolean' &&
    (value.license === null || value.license === undefined || value.license === 'CC-BY-SA-4.0') &&
    SENT_STATES.includes(value.state) &&
    typeof value.created === 'number' &&
    Number.isSafeInteger(value.created) &&
    (skin === null || isWornTexture(skin)) &&
    (cape === null || isWornTexture(cape))
  );
}

/** What the account sent, as the core answered, or null for anything else; entries
 * that do not read as the core's are left out. */
export function sentListOf(value: unknown): SentEntry[] | null {
  if (!Array.isArray(value)) return null;
  const sent = value.slice(0, SENT_MAX).filter(isSent);
  // isSent lets the service leave the three out.
  /* eslint-disable @typescript-eslint/no-unnecessary-condition */
  return sent.map((e) => ({
    ...e,
    skin: e.skin ?? null,
    cape: e.cape ?? null,
    license: e.license ?? null,
  }));
  /* eslint-enable @typescript-eslint/no-unnecessary-condition */
}

/** Waiting ones first (what the player follows), then newest first. */
export function sentOrder(list: readonly SentEntry[]): SentEntry[] {
  const rank: Record<SentState, number> = { waiting: 0, shown: 1, refused: 2, removed: 3 };
  return [...list].sort((a, b) => rank[a.state] - rank[b.state] || b.created - a.created);
}

/** What a refusal of a send, a take-back or a report says: the catalog's own words
 * where the wardrobe's would mislead. */
export function sentProblemText(problem: SkinsProblem, of: 'send' | 'mine' | 'report'): string {
  const c = strings.accounts.skins.catalog;
  if (problem === 'rate_limited') {
    return of === 'report' ? c.report.rateLimited : c.send.rateLimited;
  }
  if (problem === 'not_found') return of === 'send' ? strings.accounts.skins.problems.gone : c.gone;
  return strings.accounts.skins.problems[problem];
}
