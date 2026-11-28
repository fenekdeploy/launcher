import type { DuplicateProgress, InstanceSummary } from '../../lib/contracts';
import { ipc, onDuplicateProgress } from '../../lib/ipc';
import { duplicateName } from './duplicateName';

/**
 * "First on a duplicate": a duplicate of the installation with its worlds,
 * left unselected, for an update to go into while the original stays as it was.
 * `onProgress` hears how far the copy is.
 */
export async function duplicateFirst(
  instance: InstanceSummary,
  onProgress: (progress: DuplicateProgress) => void,
): Promise<InstanceSummary> {
  const stop = onDuplicateProgress((progress) => {
    if (progress.instanceId === instance.id && progress.phase === 'copying') onProgress(progress);
  });
  try {
    return await ipc.duplicateInstance({
      instanceId: instance.id,
      displayName: duplicateName(instance.displayName),
      worlds: true,
      screenshots: false,
      select: false,
    });
  } finally {
    stop();
  }
}
