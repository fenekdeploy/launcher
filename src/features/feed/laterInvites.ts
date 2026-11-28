/**
 * Invites the player put off with Later, or took, from the feed: by chat message,
 * with when. Kept in this computer's browser storage for a day, the most an invite
 * lasts; a storage that cannot be read or written keeps them for this run only.
 */
const KEY = 'feed.laterInvites';
/** An invite lasts a day: after that it is gone from the feed anyway. */
const KEEP_MS = 24 * 60 * 60_000;
const MAX = 200;

let memory: Map<string, number> | null = null;

function read(): Map<string, number> {
  if (memory !== null) return memory;
  const now = Date.now();
  const kept = new Map<string, number>();
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    if (typeof raw === 'object' && raw !== null && !Array.isArray(raw)) {
      for (const [id, at] of Object.entries(raw as Record<string, unknown>)) {
        if (
          /^\d{1,20}$/.test(id) &&
          typeof at === 'number' &&
          Number.isFinite(at) &&
          now - at < KEEP_MS
        ) {
          kept.set(id, at);
        }
        if (kept.size >= MAX) break;
      }
    }
  } catch {
    // Unreadable: none put off.
  }
  memory = kept;
  return kept;
}

export function isPutOff(message: number): boolean {
  return read().has(String(message));
}

export function putOff(message: number) {
  const kept = read();
  kept.set(String(message), Date.now());
  while (kept.size > MAX) {
    const oldest = kept.keys().next().value;
    if (oldest === undefined) break;
    kept.delete(oldest);
  }
  try {
    localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(kept)));
  } catch {
    // Kept for this run.
  }
}

/** For tests: nothing put off. */
export function forgetPutOff() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}
