import { useEffect, useState } from 'react';
import type { FavReady } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';

/** What a question of the waited versions came to. */
export type ReadyState =
  | { state: 'idle' | 'loading' }
  | { state: 'ready'; ready: FavReady[] }
  | { state: 'failed'; error: string };

function sound(found: unknown): FavReady[] {
  return Array.isArray(found)
    ? found.filter(
        (r): r is FavReady =>
          typeof r === 'object' &&
          r !== null &&
          typeof (r as FavReady).project === 'string' &&
          typeof (r as FavReady).versionId === 'string',
      )
    : [];
}

/**
 * Which waited versions came out (stage 4), asked of the catalog now while
 * `active` (the folder "Waiting for a version" shows): one question for all of them.
 */
export function useReady(active: boolean, tries: number): ReadyState {
  const [answer, setAnswer] = useState<ReadyState | null>(null);
  useEffect(() => {
    if (!active) return;
    let live = true;
    ipc
      .modsFavWaits(true)
      .then((found) => {
        if (live) setAnswer({ state: 'ready', ready: sound(found) });
      })
      .catch((e: unknown) => {
        if (live) setAnswer({ state: 'failed', error: describeIpcError(e) });
      });
    return () => {
      live = false;
    };
  }, [active, tries]);
  if (!active) return { state: 'idle' };
  // An older answer stays on screen while a newer one comes.
  return answer ?? { state: 'loading' };
}

/** What the feed shows: as last asked, less what was hidden; fresh rounds come by event. */
export function readyOf(found: unknown): FavReady[] {
  return sound(found);
}
