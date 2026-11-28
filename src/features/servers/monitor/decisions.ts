import type { MonitorEvent, MonitorEventKind, MyServer, MyServers } from '../../../lib/contracts';

/**
 * What a moderator decided about the player's servers and the player has not seen yet:
 * the Servers tab carries a mark until «My servers» shows it. Only when each server's
 * last decision was seen is kept, in this computer's storage; nothing goes anywhere.
 */
const KEY = 'monitor.decisions.seen';
/** Decisions older than this, with nothing remembered, are not news any more. */
const FRESH = 3 * 86_400;
/** At most this many servers are remembered (an account runs ten at most). */
const KEPT = 50;
export const SEEN_EVENT = 'monitor-decisions-seen';

export const DECISIONS: readonly MonitorEventKind[] = [
  'published',
  'rejected',
  'changed',
  'change_rejected',
  'hidden',
  'shown',
];

export interface Decision {
  server: MyServer;
  event: MonitorEvent;
}

type Seen = Record<string, number>;

function readSeen(): Seen | null {
  try {
    const raw = window.localStorage.getItem(KEY);
    if (raw === null) return null;
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) return null;
    const seen: Seen = {};
    for (const [id, at] of Object.entries(parsed).slice(0, KEPT)) {
      if (/^[0-9]{1,19}$/.test(id) && typeof at === 'number' && Number.isFinite(at)) {
        seen[id] = at;
      }
    }
    return seen;
  } catch {
    return null;
  }
}

/** The decisions not seen yet, newest first; at most one per server. */
export function unseenDecisions(mine: MyServers, now = Date.now() / 1000): Decision[] {
  const seen = readSeen();
  const found: Decision[] = [];
  for (const server of mine.servers) {
    const since = seen?.[server.id] ?? now - FRESH;
    const last = server.history
      .filter((event) => DECISIONS.includes(event.event))
      .reduce<MonitorEvent | null>(
        (best, event) => (best === null || event.at > best.at ? event : best),
        null,
      );
    if (last !== null && last.at > since) found.push({ server, event: last });
  }
  return found.sort((a, b) => b.event.at - a.event.at);
}

/** Every decision shown counts as seen; the Servers tab loses its mark. */
export function markSeen(mine: MyServers): void {
  const seen: Seen = {};
  for (const server of mine.servers.slice(0, KEPT)) {
    const last = Math.max(
      0,
      ...server.history.filter((event) => DECISIONS.includes(event.event)).map((e) => e.at),
    );
    seen[server.id] = last;
  }
  try {
    window.localStorage.setItem(KEY, JSON.stringify(seen));
  } catch {
    // Not kept: the mark comes back next start.
  }
  window.dispatchEvent(new Event(SEEN_EVENT));
}
