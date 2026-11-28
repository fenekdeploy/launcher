import type { WorldsPreview, WorldsProblem } from '../../lib/contracts';
import { ipc, worldsProblemOf } from '../../lib/ipc';
import { worldsErrorText } from '../worlds/useWorlds';

// What the world behind an invite code is, asked of the service at most so often and
// kept while the launcher runs: the chat's invite cards and the feed's share it.

/** A world's facts are read again after this long (who hosts it changes). */
const PREVIEW_HOLDS_MS = 5 * 60_000;
/** A code the service refused is asked again only after this long. */
const REFUSAL_HOLDS_MS = 60_000;
/**
 * Cards look by themselves at most this many times in this long; after that each one
 * waits for a press. The service counts the player's looks, and a chat full of codes
 * from someone else must not use them all up.
 */
const LOOKS_BY_THEMSELVES = 12;
const LOOKS_WINDOW_MS = 10 * 60_000;
/** What the service says of a code itself: no Join to offer. Others pass (the network). */
const REFUSALS: readonly WorldsProblem[] = [
  'invalid',
  'invite_invalid',
  'not_found',
  'forbidden',
  'banned',
];

export type Looked =
  | { preview: WorldsPreview }
  /** The code itself was refused: expired, used up, not for this player. */
  | { refused: string }
  /** Asking did not work this time (the network, the service busy): ask again later. */
  | { failed: string };

/** What each code showed, kept while the launcher runs: a chat opened again asks nothing. */
const looked = new Map<string, { at: number; result: Looked }>();
export const looking = new Map<string, Promise<Looked>>();
/** When cards looked by themselves, within the last window. */
const lookedByThemselves: number[] = [];

/** What is still known of a code, if it is recent enough to show. */
export function known(code: string): Looked | null {
  const kept = looked.get(code);
  if (kept === undefined) return null;
  const holds = 'preview' in kept.result ? PREVIEW_HOLDS_MS : REFUSAL_HOLDS_MS;
  return Date.now() - kept.at < holds ? kept.result : null;
}

/** Whether a card may look without a press now; counts the look when it may. */
export function mayLookByItself(): boolean {
  const now = Date.now();
  while (lookedByThemselves.length > 0 && now - (lookedByThemselves[0] ?? now) >= LOOKS_WINDOW_MS) {
    lookedByThemselves.shift();
  }
  if (lookedByThemselves.length >= LOOKS_BY_THEMSELVES) return false;
  lookedByThemselves.push(now);
  return true;
}

/** The facts of the world behind a code: read only, nothing is joined. */
export function look(code: string): Promise<Looked> {
  const kept = known(code);
  if (kept !== null) return Promise.resolve(kept);
  const under = looking.get(code);
  if (under !== undefined) return under;
  const question = ipc
    .worldsPreview(code)
    .then(
      (preview): Looked => ({ preview }),
      (e: unknown): Looked => {
        const problem = worldsProblemOf(e);
        return problem !== null && REFUSALS.includes(problem)
          ? { refused: worldsErrorText(e) }
          : { failed: worldsErrorText(e) };
      },
    )
    .then((result) => {
      if (!('failed' in result)) looked.set(code, { at: Date.now(), result });
      return result;
    })
    .finally(() => {
      looking.delete(code);
    });
  looking.set(code, question);
  return question;
}
