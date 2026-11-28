import { ipc } from '../../lib/ipc';
import { withCopy } from '../undo/copyGuard';

/** A newer version for a file of an installation. */
export interface UpdateStep {
  /** The file now, relative to the game folder. */
  path: string;
  toVersionId: string;
}

/**
 * Updates the files one after another, as "Update all" in the Mods tab and on the
 * feed's card do. One that cannot go (something missing or in the way, or a download
 * a metered connection asks about) is counted and left for the player to open.
 * `onStep` hears after each file: how many are done and how many failed.
 */
export async function updateEach(
  instanceId: string,
  steps: readonly UpdateStep[],
  onStep: (done: number, failed: number) => void,
  kept = false,
): Promise<{ failed: number }> {
  // What they replace is kept and the worlds copied first, for "Put back as it was"
  // the player may go on without the copy. Cancelled, nothing changes.
  if (!kept && steps.length > 0)
    await withCopy(instanceId, (withoutCopy) =>
      ipc.modsKeepOld({ instanceId, paths: steps.map((s) => s.path), withoutCopy }),
    );
  let failed = 0;
  for (const [index, step] of steps.entries()) {
    const world = /^saves\/([^/]+)\/datapacks\//.exec(step.path)?.[1] ?? null;
    const payload = {
      instanceId,
      version: step.toVersionId,
      world,
      replaces: step.path,
    };
    try {
      const plan = await ipc.modsPlan(payload);
      const ready =
        plan.missing.length === 0 && plan.conflicts.length === 0 && plan.approval === null;
      if (ready) await ipc.modsInstall(payload);
      else failed += 1;
    } catch {
      failed += 1;
    }
    onStep(index + 1, failed);
  }
  return { failed };
}
