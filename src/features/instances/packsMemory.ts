import type { ModsHit } from '../../lib/contracts';

/** The most downloaded modpacks read last this run: the list shows them at once on the
 * next visit while it asks again, so the column does not grow under the player. */
export const popularPacks: { last: ModsHit[] } = { last: [] };

/** Forgets the modpacks read this run (tests start afresh). */
export function forgetPopularPacks() {
  popularPacks.last = [];
}
