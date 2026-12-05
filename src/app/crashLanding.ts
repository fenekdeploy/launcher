// After a game crash the launcher opens on the installation that crashed, with its
// crash card in sight, once per crash: the main window is often made anew after a
// run (the default "during game" mode, or a phone that let the launcher's screen go),
// and a new window would otherwise open on the start screen.
import type { AppSnapshot } from '../lib/contracts';

const KEY = 'crash.shown';

/** The crash the player has not been taken to yet. */
export interface CrashToShow {
  runId: string;
  instanceId: string;
}

function shownRun(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

/** Remembers that the player was taken to this crash, so later starts open as usual. */
export function markCrashShown(runId: string): void {
  try {
    localStorage.setItem(KEY, runId);
  } catch {
    // Without storage the crash is shown again by the next window: only a repeat.
  }
}

/** The last run's crash, when the player has not been taken to it yet. */
export function crashToShow(snapshot: AppSnapshot): CrashToShow | null {
  const run = snapshot.lastRun;
  if (
    snapshot.currentRun !== null ||
    run === null ||
    run.kind !== 'game' ||
    // A crash search's runs are told by its own card.
    run.probe !== undefined ||
    run.diagnosis === null ||
    run.instanceId === null
  )
    return null;
  const instanceId = run.instanceId;
  if (!snapshot.instances.some((instance) => instance.id === instanceId)) return null;
  if (shownRun() === run.runId) return null;
  return { runId: run.runId, instanceId };
}
