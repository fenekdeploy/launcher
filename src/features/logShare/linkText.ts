import { numberLocale } from '../../lib/strings';

/** The address as the player reads it: without the scheme. */
export const shownLink = (url: string) => url.replace(/^https:\/\//, '');

/** The day a link stops opening: "17 December", with the year when it is not this one. */
export function goneOn(at: string, now = Date.now()): string {
  const moment = Date.parse(at);
  if (Number.isNaN(moment)) return '';
  const date = new Date(moment);
  const day = new Intl.DateTimeFormat(numberLocale(), {
    ...(date.getFullYear() === new Date(now).getFullYear() ? {} : { year: 'numeric' as const }),
    month: 'long',
    day: 'numeric',
  }).format(date);
  // Some languages end the year with a shortened word and its dot, which would stand
  // before the sentence's own.
  return day.replace(/\s\p{L}{1,3}\.$/u, '');
}
