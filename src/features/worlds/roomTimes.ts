// When a room's world is open, as its feed tells it: the times it was opened and
// closed over the last 30 days (the service keeps no more).
import type { WorldsActivity } from '../../lib/contracts';

/** One time the world was open, in Unix seconds. */
export interface Opening {
  from: number;
  to: number;
}

/** A world open longer than this is counted only this long: a host that never closed. */
const LONGEST_S = 24 * 3600;

/**
 * The times a room's world was open: each opening with the closing after it; one
 * still open ends `now` while the room is hosted, and is left out otherwise (its
 * closing is older than the feed or was lost).
 */
export function openings(
  events: readonly WorldsActivity[],
  hosting: boolean,
  now: number,
): Opening[] {
  const times = events
    .filter((e) => (e.kind === 'opened' || e.kind === 'closed') && Number.isFinite(e.at))
    .slice()
    .sort((a, b) => a.at - b.at);
  const found: Opening[] = [];
  let open: number | null = null;
  for (const event of times) {
    if (event.kind === 'opened') {
      open ??= event.at;
    } else if (open !== null) {
      if (event.at > open) found.push({ from: open, to: Math.min(event.at, open + LONGEST_S) });
      open = null;
    }
  }
  if (open !== null && hosting && now > open) {
    found.push({ from: open, to: Math.min(now, open + LONGEST_S) });
  }
  return found;
}

/** The middle of a list of numbers, or null for none. */
function median(values: number[]): number | null {
  if (values.length === 0) return null;
  const sorted = values.slice().sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? (sorted[mid] ?? 0)
    : ((sorted[mid - 1] ?? 0) + (sorted[mid] ?? 0)) / 2;
}

/** Minutes after local midnight. */
function minuteOfDay(seconds: number): number {
  const date = new Date(seconds * 1000);
  return date.getHours() * 60 + date.getMinutes();
}

/**
 * The hours the world is usually open, in local time and to the hour: the middle
 * start and the middle end of its openings. Null with fewer than three openings,
 * too few to call usual. A closing after midnight counts past 24:00, so an evening
 * that ends at 01:00 is not taken for one that starts at night.
 */
export function usualHours(list: readonly Opening[]): { from: number; to: number } | null {
  if (list.length < 3) return null;
  const starts = list.map((o) => minuteOfDay(o.from));
  const ends = list.map((o) => {
    const start = minuteOfDay(o.from);
    const end = start + Math.round((o.to - o.from) / 60);
    return end;
  });
  const from = median(starts);
  const to = median(ends);
  if (from === null || to === null) return null;
  const fromHour = Math.floor(from / 60);
  const toHour = Math.min(fromHour + 24, Math.max(fromHour + 1, Math.round(to / 60)));
  return { from: fromHour, to: toHour % 24 };
}

/** Hours open on each day of the week, Monday first, by the day each opening began. */
export function weekHours(list: readonly Opening[]): number[] {
  const days = [0, 0, 0, 0, 0, 0, 0];
  for (const o of list) {
    // Sunday is 0 in JavaScript: Monday comes first here.
    const day = (new Date(o.from * 1000).getDay() + 6) % 7;
    days[day] = (days[day] ?? 0) + (o.to - o.from) / 3600;
  }
  return days;
}

/** How many times the world was opened in the feed's days. */
export function timesOpened(events: readonly WorldsActivity[]): number {
  return events.filter((e) => e.kind === 'opened').length;
}
