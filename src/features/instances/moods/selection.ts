// The rules of choosing blocks for an installation by mood: how many, one block
// that makes a new world at most, and pairs that do not go together. Pure, so the
// builder and its tests share them.
import type { ModsMoods } from '../../../lib/contracts';

/** At least one block besides the base. */
export const MIN_BLOCKS = 1;
/** At most this many blocks… */
export const MAX_BLOCKS = 6;
/** …and this many on a computer with little memory. */
export const MAX_BLOCKS_WEAK = 4;
/** "Surprise me" picks this many, as many as the mood has and the rules let in. */
const SURPRISE_COUNTS = [3, 4] as const;

/** What the choice is checked against. */
export interface Rules {
  /** Blocks that change how worlds are made. */
  world: ReadonlySet<string>;
  apart: readonly (readonly [string, string])[];
  max: number;
}

/** Why a block cannot be added now. */
export type Blocked =
  | { kind: 'max' }
  /** Another block already changes the world. */
  | { kind: 'world'; by: string }
  /** It does not go with one already chosen. */
  | { kind: 'apart'; by: string };

export function rulesOf(data: Pick<ModsMoods, 'blocks' | 'apart'>, max: number): Rules {
  return {
    world: new Set(data.blocks.filter((b) => b.world).map((b) => b.key)),
    apart: data.apart,
    max: Number.isFinite(max)
      ? Math.max(MIN_BLOCKS, Math.min(MAX_BLOCKS, Math.floor(max)))
      : MIN_BLOCKS,
  };
}

/** Why `key` cannot join the chosen blocks; null when it can, or is chosen already. */
export function blockedBy(key: string, chosen: readonly string[], rules: Rules): Blocked | null {
  if (chosen.includes(key)) return null;
  if (rules.world.has(key)) {
    const other = chosen.find((k) => rules.world.has(k));
    if (other !== undefined) return { kind: 'world', by: other };
  }
  for (const [a, b] of rules.apart) {
    if (key === a && chosen.includes(b)) return { kind: 'apart', by: b };
    if (key === b && chosen.includes(a)) return { kind: 'apart', by: a };
  }
  if (chosen.length >= rules.max) return { kind: 'max' };
  return null;
}

/** The chosen blocks with `key` taken out, or put in when the rules let it. */
export function toggle(chosen: readonly string[], key: string, rules: Rules): string[] {
  if (chosen.includes(key)) return chosen.filter((k) => k !== key);
  return blockedBy(key, chosen, rules) === null ? [...chosen, key] : [...chosen];
}

/** As many of `keys` as the rules let in, in their order (a mood's preset). */
export function fit(keys: readonly string[], rules: Rules): string[] {
  return keys.reduce<string[]>(
    (chosen, key) => (blockedBy(key, chosen, rules) === null ? [...chosen, key] : chosen),
    [],
  );
}

/**
 * "Surprise me": three or four of the mood's blocks at random that go together, unlike
 * `current` when the mood has another such set. `random` gives numbers in [0, 1).
 */
export function surprise(
  blocks: readonly string[],
  rules: Rules,
  current: readonly string[] = [],
  random: () => number = Math.random,
): string[] {
  const same = (a: readonly string[]) =>
    a.length === current.length && a.every((k) => current.includes(k));
  let picked: string[] = [];
  for (let attempt = 0; attempt < 8; attempt += 1) {
    const order = [...new Set(blocks)];
    for (let i = order.length - 1; i > 0; i -= 1) {
      const j = Math.floor(random() * (i + 1));
      [order[i], order[j]] = [order[j] as string, order[i] as string];
    }
    const want = Math.min(
      rules.max,
      SURPRISE_COUNTS[Math.floor(random() * SURPRISE_COUNTS.length)] ?? 3,
    );
    picked = fit(order, { ...rules, max: want });
    if (!same(picked)) return picked;
  }
  return picked;
}

/** The base and the chosen blocks together: mods and bytes. */
export function totals(
  data: Pick<ModsMoods, 'base' | 'blocks'>,
  chosen: readonly string[],
): { mods: number; size: number } {
  return data.blocks
    .filter((b) => chosen.includes(b.key))
    .reduce((sum, b) => ({ mods: sum.mods + b.mods, size: sum.size + b.size }), {
      mods: data.base.mods,
      size: data.base.size,
    });
}
