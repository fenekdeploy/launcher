import type { ContentJobView, ContentWork } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { appStore } from '../../lib/store';

/** The content queue's jobs as the store has them now. */
function jobsNow(): ContentJobView[] {
  const state = appStore.getState();
  return state.status === 'ready' ? (state.snapshot.contentJobs ?? []) : [];
}

const over = (job: ContentJobView) => job.state === 'done' || job.state === 'failed';

/**
 * Queues content work on an installation: the dialog that asked closes at once,
 * "Downloads" shows the job. Resolves with the job's id once it is queued.
 */
export function enqueueContent(
  instanceId: string,
  title: string,
  work: ContentWork,
): Promise<string> {
  return ipc.modsEnqueueContent({ instanceId, title, work });
}

/**
 * Hears when a queued job is over: its last view once done or failed, null when it left
 * the queue without finishing (the player stopped it). `onChange` hears each view on the way.
 */
export function whenContentOver(
  id: string,
  onChange?: (job: ContentJobView) => void,
): Promise<ContentJobView | null> {
  return new Promise((resolve) => {
    let seen = false;
    let last: ContentJobView | undefined;
    let stop: (() => void) | null = null;
    const check = () => {
      const job = jobsNow().find((j) => j.id === id);
      if (job !== undefined) seen = true;
      if (job !== undefined && job !== last) {
        last = job;
        onChange?.(job);
      }
      if (job !== undefined && over(job)) {
        stop?.();
        resolve(job);
      } else if (job === undefined && seen) {
        stop?.();
        resolve(null);
      }
    };
    stop = appStore.subscribe(check);
    check();
  });
}
