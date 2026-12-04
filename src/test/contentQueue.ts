import type { ContentJobView, ContentWork } from '../lib/contracts';
import { snapshotFixture } from './fixtures';

interface Queued {
  instanceId: string;
  title: string;
  work: ContentWork;
}

/** Job ids stay unique across tests, as the core's are. */
let serial = 0;

/**
 * The content queue as the core would run it, for tests: each queued job is over
 * at once, as `finish` says (done by default), and the store's snapshot lists it.
 */
export function contentQueue(finish: (job: Queued) => Partial<ContentJobView> = () => ({})) {
  const jobs: ContentJobView[] = [];
  const queued: Queued[] = [];
  const answers = {
    mods_enqueue_content: (args: Record<string, unknown>) => {
      const job = (args.request as { payload: Queued }).payload;
      queued.push(job);
      serial += 1;
      const id = `job-${String(serial)}`;
      const total = job.work.kind === 'update_all' ? job.work.steps.length : 0;
      jobs.push({
        id,
        instanceId: job.instanceId,
        kind: job.work.kind,
        title: job.title,
        state: 'done',
        phase: null,
        bytes: 0,
        totalBytes: 0,
        done: total,
        total,
        failed: 0,
        world: null,
        error: null,
        ...finish(job),
      });
      return id;
    },
    get_app_snapshot: () => snapshotFixture({ contentJobs: jobs }),
  };
  return { answers, queued, jobs };
}
