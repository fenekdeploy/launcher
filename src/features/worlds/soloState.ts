import type { WorldsSolo, WorldsState } from '../../lib/contracts';

/** The game's own world, while the chosen installation's game plays it. */
export function soloOf(state: WorldsState, instanceId: string): WorldsSolo | null {
  const solo = state.solo ?? null;
  return solo !== null && solo.instanceId === instanceId ? solo : null;
}

/** Whether the world can be opened for friends from here, or is open. A game with mods the
 * catalog lacks cannot be opened automatically: friends could not install them. */
export function canInvite(solo: WorldsSolo): boolean {
  if (solo.reach !== 'linked') return false;
  if (solo.open === null && phoneTooWeak(solo)) return false;
  if (solo.open === null && (solo.harmfulMods?.length ?? 0) > 0) return false;
  return (
    solo.open !== null ||
    (solo.world !== null && solo.missingMods.every((m) => m.state === 'ready'))
  );
}

/** A computer lets the mod's 8 friends in; a phone fewer, by its tier (stage 15). */
const COMPUTER_LIMIT = 8;

/** The game plays on a phone that lets fewer friends in than a computer: how many. */
export function phoneLimit(solo: WorldsSolo): number | null {
  return solo.limit > 0 && solo.limit < COMPUTER_LIMIT ? solo.limit : null;
}

/** The game plays its own world on a phone too weak to keep it for friends. */
export function phoneTooWeak(solo: WorldsSolo): boolean {
  return solo.reach === 'linked' && solo.world !== null && solo.limit === 0;
}

/** The game plays its own world with mods the catalog blocks as harmful (never allowed). */
export function blockedByHarmful(solo: WorldsSolo): boolean {
  return (
    solo.reach === 'linked' &&
    solo.open === null &&
    solo.world !== null &&
    (solo.harmfulMods?.length ?? 0) > 0
  );
}

/** The game plays its own world with mods friends could not install automatically: the
 * catalog looks for them, or did not find them. */
export function blockedByMods(solo: WorldsSolo): boolean {
  return (
    solo.reach === 'linked' &&
    solo.open === null &&
    solo.world !== null &&
    (solo.harmfulMods?.length ?? 0) === 0 &&
    solo.missingMods.some((m) => m.state !== 'ready')
  );
}
