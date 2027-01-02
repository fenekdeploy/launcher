// Which of a mod's places to film in the window offers at once.

interface Landed {
  id: string;
  land: string;
}

/** How many places are offered together. */
export const SHOWN = 3;

/** The places in a random order where neighbours are of different lands as far as there are. */
export function mixed<T extends Landed>(places: readonly T[], random = Math.random): T[] {
  const left = [...places];
  const out: T[] = [];
  while (left.length > 0) {
    const recent = out.slice(1 - SHOWN).map((p) => p.land);
    const fresh = left.filter((p) => !recent.includes(p.land));
    const from = fresh.length > 0 ? fresh : left;
    const next = from[Math.floor(random() * from.length)] ?? from[0];
    if (next === undefined) break;
    out.push(next);
    left.splice(left.indexOf(next), 1);
  }
  return out;
}

/** The places offered after `at`, going round: every place comes up before one repeats. */
export function offered<T>(order: readonly T[], at: number): T[] {
  return Array.from(
    { length: Math.min(SHOWN, order.length) },
    (_, i) => order[(at + i) % order.length],
  ).filter((p) => p !== undefined);
}
