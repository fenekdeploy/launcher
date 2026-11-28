import { numberLocale, strings } from './strings';

const DAY_MS = 86_400_000;

/** Calendar days from `at` to `now` in local time: 0 today, 1 yesterday; never below 0. */
export function calendarDays(at: number, now = Date.now()): number {
  const day = (time: number) => {
    const date = new Date(time);
    return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / DAY_MS;
  };
  return Math.max(0, Math.round(day(now) - day(at)));
}

/** "today", "yesterday", "3 days ago": by calendar day, in the interface language. */
export function daysAgo(at: number, now = Date.now()): string {
  return new Intl.RelativeTimeFormat(numberLocale(), { numeric: 'auto' }).format(
    -calendarDays(at, now),
    'day',
  );
}

/** "now", "5 minutes ago", "3 hours ago", then by calendar day: `at` in seconds. */
export function agoText(at: number, now = Date.now()): string {
  const secs = Math.max(0, Math.floor(now / 1000 - at));
  const time = new Intl.RelativeTimeFormat(numberLocale(), { numeric: 'auto' });
  if (secs < 60) return time.format(0, 'second');
  if (secs < 3600) return time.format(-Math.floor(secs / 60), 'minute');
  if (secs < 86_400) return time.format(-Math.floor(secs / 3600), 'hour');
  return daysAgo(at * 1000, now);
}

/**
 * A date said briefly: "today, 19:55" or "yesterday, 19:55" for the last two days, "3 October"
 * before, with the year when it is not this one; '' when it does not parse. `time: 'always'`
 * keeps the time on older days too (one day can hold several backups); `capital` is for a date
 * that starts its line ("Today, 19:55").
 */
export function shortWhen(
  at: string,
  { time = 'recent', capital = false }: { time?: 'recent' | 'always'; capital?: boolean } = {},
  now = Date.now(),
): string {
  const moment = Date.parse(at);
  if (Number.isNaN(moment)) return '';
  const date = new Date(moment);
  const clock = { hour: 'numeric', minute: '2-digit' } as const;
  if (calendarDays(moment, now) <= 1) {
    const day = daysAgo(moment, now);
    return strings.dates.dayTime({
      day: capital ? day.charAt(0).toLocaleUpperCase(numberLocale()) + day.slice(1) : day,
      time: new Intl.DateTimeFormat(numberLocale(), clock).format(date),
    });
  }
  return new Intl.DateTimeFormat(numberLocale(), {
    ...(date.getFullYear() === new Date(now).getFullYear() ? {} : { year: 'numeric' as const }),
    month: 'long',
    day: 'numeric',
    ...(time === 'always' ? clock : {}),
  }).format(date);
}
