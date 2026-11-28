import { numberLocale } from '../../lib/strings';

/** The address as the player reads it: without the scheme. */
export const shownLink = (url: string) => url.replace(/^https:\/\//, '');

/** The day a link stops opening: "17 December", with the year when it is not this one. */
export function goneOn(at: string, now = Date.now()): string {
  const moment = Date.parse(at);
  if (Number.isNaN(moment)) return '';
  const date = new Date(moment);
  return new Intl.DateTimeFormat(numberLocale(), {
    ...(date.getFullYear() === new Date(now).getFullYear() ? {} : { year: 'numeric' as const }),
    month: 'long',
    day: 'numeric',
  }).format(date);
}
