import { useSyncExternalStore } from 'react';

/**
 * "Update all" pressed on a feed card, by installation: it goes on when the player
 * leaves the feed, and the card shows where it stands when they come back.
 */
export interface UpdateRun {
  total: number;
  done: number;
  failed: number;
  /** The title of the file being updated now. */
  current: string;
  finished: boolean;
  /** The worlds are being copied first. */
  copying?: boolean;
}

const runs = new Map<string, UpdateRun>();
const listeners = new Set<() => void>();

export function setUpdateRun(instanceId: string, run: UpdateRun | null) {
  if (run === null) runs.delete(instanceId);
  else runs.set(instanceId, run);
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useUpdateRun(instanceId: string): UpdateRun | undefined {
  return useSyncExternalStore(subscribe, () => runs.get(instanceId));
}

/** For tests: nothing runs. */
export function forgetUpdateRuns() {
  runs.clear();
}
