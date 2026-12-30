// The words of the achievements: a launcher achievement's name and how it is
// earned from the catalogs, a group's heading, and the day one was earned.
import type { AchievementItem } from '../../lib/contracts';
import { formatSent, numberLocale, strings } from '../../lib/strings';
import { sentOf } from './sent';

const t = strings.achievements;

type How = string | ((values: { count: number }) => string);
type Words = { name: string; how: How };

/** An achievement's name and how it is earned: from the catalogs, else as the signed
 * book brought them (one added after this launcher was built); none without either. */
export function words(item: AchievementItem): { name: string; how: string } | null {
  const found = (t.items as unknown as Record<string, Words | undefined>)[item.id];
  if (found === undefined) {
    const sent = sentOf(item.id);
    return sent === undefined
      ? null
      : { name: sent.name, how: formatSent(sent.how, { count: item.need }) };
  }
  const how = typeof found.how === 'string' ? found.how : found.how({ count: item.need });
  return { name: found.name, how };
}

/** A group's heading. */
export function groupName(id: string): string | null {
  return (t.groups as unknown as Record<string, string | undefined>)[id] ?? null;
}

/** "14 Nov", with the year when it is not this one: `at` in Unix seconds. */
export function day(at: number, now = Date.now()): string {
  const date = new Date(at * 1000);
  const text = new Intl.DateTimeFormat(numberLocale(), {
    ...(date.getFullYear() === new Date(now).getFullYear() ? {} : { year: 'numeric' as const }),
    month: 'short',
    day: 'numeric',
  }).format(date);
  // Kept on one line: "28 Dec" never leaves its month alone on the next.
  return text.replace(/\s/g, '\u00a0');
}
