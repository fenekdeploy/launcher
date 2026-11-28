import type { ServerAd } from '../../lib/contracts';

/** How the list is put in order: the service's own (weight), or newest. */
export type Order = 'popular' | 'newest';

/** The search box takes at most this many characters. */
export const QUERY_MAX_LENGTH = 64;

/** The release numbers of a version id ("1.21.11" → [1, 21, 11]), or null for a
 * snapshot or anything else that is not numbers and dots. */
function numbers(version: string): number[] | null {
  if (!/^\d+(\.\d+)*$/.test(version)) return null;
  return version.split('.').map(Number);
}

/** Newer versions first: releases by their numbers, then the rest by name. */
export function newerFirst(a: string, b: string): number {
  const x = numbers(a);
  const y = numbers(b);
  if (x === null || y === null) {
    if (x !== null) return -1;
    if (y !== null) return 1;
    return a < b ? -1 : a > b ? 1 : 0;
  }
  for (let i = 0; i < Math.max(x.length, y.length); i += 1) {
    const d = (y[i] ?? 0) - (x[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

/** The ads that match the search, in the name or the address. There are too few ads
 * to filter them by version or type; the catalog behind «More servers…» does that. */
export function filterAds(ads: readonly ServerAd[], search: string): ServerAd[] {
  const query = search.trim().slice(0, QUERY_MAX_LENGTH).toLocaleLowerCase();
  if (query === '') return [...ads];
  return ads.filter(
    (ad) => ad.name.toLocaleLowerCase().includes(query) || ad.address.toLowerCase().includes(query),
  );
}

/** The ads in `order`; ties keep the service's order. */
export function sortAds(ads: readonly ServerAd[], order: Order): ServerAd[] {
  if (order === 'popular') return [...ads];
  const key = (ad: ServerAd) => ad.startsAt ?? -1;
  return ads
    .map((ad, index) => ({ ad, index }))
    .sort((a, b) => key(b.ad) - key(a.ad) || a.index - b.index)
    .map(({ ad }) => ad);
}
