import type { SaveSummary, SaveSync } from '../../../lib/contracts';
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

/** "in the cloud", "open on Honor 200": where a world stands with the player's cloud. */
export function syncText(sync: SaveSync | null): string | null {
  if (sync === null) return null;
  switch (sync.state) {
    case 'copy':
      return sync.device === null ? t.sync.copyElsewhere : t.sync.copy({ device: sync.device });
    case 'openElsewhere':
      return sync.device === null ? t.sync.openElsewhere : t.sync.open({ device: sync.device });
    default:
      return t.sync[sync.state];
  }
}

/** "Survival · 41 h · today · in the cloud": what is known of a world, in one line. What
 * needs a look before a press (open elsewhere, a second copy) stands alone, and a world kept
 * here says so first, so a narrow row never cuts it. */
export function saveLine(world: SaveSummary, sync: SaveSync | null, now = Date.now()): string {
  const first = sync?.state === 'openElsewhere' || sync?.state === 'copy';
  // A row has room for that alone; the rest is in the world's own window.
  if (first) return syncText(sync) ?? '';
  if (sync?.state === 'hereOnly')
    return [syncText(sync), world.lastPlayed === null ? null : whenText(world.lastPlayed, now)]
      .filter((part) => part !== null)
      .join(' · ');
  return [
    world.mode === null ? null : t.modes[world.mode],
    world.playedTicks === null ? null : playedText(world.playedTicks),
    world.lastPlayed === null ? null : whenText(world.lastPlayed, now),
    syncText(sync),
  ]
    .filter((part) => part !== null)
    .join(' · ');
}
