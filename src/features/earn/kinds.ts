// Earn prices: each platform has its own price per 1000 counted views,
// and YouTube Shorts have theirs apart from YouTube videos.
import type { EarnKind, EarnRules } from '../../lib/contracts';
import { strings } from '../../lib/strings';

export const KINDS: readonly EarnKind[] = [
  'youtube',
  'shorts',
  'vk',
  'twitch',
  'telegram',
  'vkpost',
  'rutube',
  'twitchclip',
];

/** The platforms' own names; they are not translated. */
const BRANDS: Partial<Record<EarnKind, string>> = {
  youtube: 'YouTube',
  shorts: 'YouTube Shorts',
  vk: 'VK',
  twitch: 'Twitch',
  telegram: 'Telegram',
  rutube: 'Rutube',
};

/** A kind's name for people: the platform's own, or words for VK posts and Twitch clips. */
export function kindName(kind: EarnKind): string {
  return BRANDS[kind] ?? strings.earn.kinds[kind === 'vkpost' ? 'vkpost' : 'twitchclip'];
}

/** The price of each kind; an older service has one price for all. */
export function rateOf(rules: EarnRules, kind: EarnKind): number {
  return rules.ratesPer1000Micro?.[kind] ?? rules.ratePer1000Micro;
}

/** The one price every kind has, or null when they differ. */
export function oneRate(rules: EarnRules): number | null {
  const [first, ...rest] = KINDS.map((kind) => rateOf(rules, kind));
  return first !== undefined && rest.every((rate) => rate === first) ? first : null;
}

/** The highest price of all kinds. */
export function topRate(rules: EarnRules): number {
  return Math.max(...KINDS.map((kind) => rateOf(rules, kind)));
}
