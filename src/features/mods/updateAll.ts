import { ipc } from '../../lib/ipc';
import { enqueueContent, whenContentOver } from '../downloads/contentJobs';
import { withCopy } from '../undo/copyGuard';

/** A newer version for a file of an installation. */
export interface UpdateStep {
  /** The file now, relative to the game folder. */
  path: string;
  toVersionId: string;
}

/**
 * Updates the files one after another in the content queue, as "Update all" in
 * the Mods tab and on the feed's card do; "Downloads" shows it too. One that cannot go
 * (something missing or in the way, or a download a metered connection asks about) is
 * counted and left for the player to open. `onStep` hears how many are done and how many
 * failed; a job the player stopped in "Downloads" ends with what it did.
 */
export async function updateEach(
  instanceId: string,
  steps: readonly UpdateStep[],
  onStep: (done: number, failed: number) => void,
  kept = false,
): Promise<{ failed: number }> {
  if (steps.length === 0) return { failed: 0 };
  // What they replace is kept and the worlds copied first, for "Put back as it was"
  // the player may go on without the copy. Cancelled, nothing changes.
  if (!kept)
    await withCopy(instanceId, (withoutCopy) =>
      ipc.modsKeepOld({ instanceId, paths: steps.map((s) => s.path), withoutCopy }),
    );
  const job = await enqueueContent(instanceId, '', {
    kind: 'update_all',
    steps: steps.map(({ path, toVersionId }) => ({ path, toVersionId })),
  });
  let failed = 0;
  let done = 0;
  const last = await whenContentOver(job, (view) => {
    if (view.done === done && view.failed === failed) return;
    done = view.done;
    failed = view.failed;
    onStep(done, failed);
  });
  // Stopped or failed: the last step closes the count, so the tab leaves "Updating".
  if (last === null || last.state === 'failed') {
    onStep(steps.length, steps.length - done + failed);
    return { failed: steps.length - done + failed };
  }
  return { failed: last.failed };
}
