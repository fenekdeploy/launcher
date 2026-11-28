import { MAX_QUERY, isEmptyQuery, normalizeQuery } from './palette';

/**
 * What the player searched for in the palette and then chose a row of, newest first,
 * at most `MAX_RECENT`. Kept only in this computer's browser storage and never sent
 * anywhere; a storage that cannot be read or written keeps them for this run only.
 */
const KEY = 'palette.recent';
export const MAX_RECENT = 4;

let memory: string[] | null = null;

/** A kept query as the palette would search it, or null when it is not one. */
function clean(item: unknown): string | null {
  if (typeof item !== 'string' || item.length > MAX_QUERY * 2) return null;
  const query = normalizeQuery(item);
  return isEmptyQuery(query) ? null : query;
}

export function recentQueries(): string[] {
  if (memory !== null) return memory;
  const kept: string[] = [];
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    if (Array.isArray(raw)) {
      for (const item of raw.slice(0, MAX_RECENT * 4)) {
        const query = clean(item);
        if (query !== null && !kept.some((k) => same(k, query))) kept.push(query);
        if (kept.length === MAX_RECENT) break;
      }
    }
  } catch {
    // Unreadable: none kept.
  }
  memory = kept;
  return kept;
}

function same(a: string, b: string): boolean {
  return a.toLocaleLowerCase() === b.toLocaleLowerCase();
}

/** Puts `raw` first, once. */
export function rememberQuery(raw: string) {
  const query = clean(raw);
  if (query === null) return;
  memory = [query, ...recentQueries().filter((item) => !same(item, query))].slice(0, MAX_RECENT);
  try {
    localStorage.setItem(KEY, JSON.stringify(memory));
  } catch {
    // Kept for this run.
  }
}

/** For tests: none kept. */
export function forgetRecentQueries() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}
