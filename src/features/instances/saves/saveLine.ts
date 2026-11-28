import type { SaveSummary } from '../../../lib/contracts';
import { numberLocale, strings } from '../../../lib/strings';
import { calendarDays, daysAgo } from '../../../lib/time';

const t = strings.details.saves;

/** Game ticks in a second. */
const TICKS = 20;

/** "41 h", "3 h 20 min", "8 min" or "under a minute": how long a world was open. */
export function playedText(ticks: number): string {
  const minutes = Math.floor(ticks / TICKS / 60);
  if (minutes < 1) return t.playedLess;
  if (minutes < 60) return t.playedMinutes({ count: minutes });
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  // Past a day of play the minutes no longer tell anything.
  if (rest === 0 || hours >= 10) return t.playedHours({ count: hours });
  return t.playedBoth({ hours, minutes: rest });
}

/** "today", "yesterday", "2 Nov." or "2 Nov. 2024": when a world was last played. */
export function whenText(at: number, now = Date.now()): string {
  if (calendarDays(at, now) <= 1) return daysAgo(at, now);
  const date = new Date(at);
  return new Intl.DateTimeFormat(numberLocale(), {
    ...(date.getFullYear() === new Date(now).getFullYear() ? {} : { year: 'numeric' as const }),
    month: 'short',
    day: 'numeric',
  }).format(date);
}

/** "Survival · 41 h · today": what is known of a world, in one line. */
export function saveLine(world: SaveSummary, now = Date.now()): string {
  return [
    world.mode === null ? null : t.modes[world.mode],
    world.playedTicks === null ? null : playedText(world.playedTicks),
    world.lastPlayed === null ? null : whenText(world.lastPlayed, now),
  ]
    .filter((part) => part !== null)
    .join(' · ');
}
