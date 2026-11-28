import type { ModsProject, SiteLink } from '../../lib/contracts';
import { ipc, isLauncherError } from '../../lib/ipc';

/** How long a project read stays fresh for the cards of this run. */
const KEEP_MS = 5 * 60_000;

/** Reads this run, by kind and slug: several cards of one project ask once. */
const reads = new Map<string, { at: number; project: Promise<ModsProject | null> }>();

/** Forgets the reads of this run (tests start afresh). */
export function forgetSharedProjects() {
  reads.clear();
}

/** The catalog's project by its slug; null when the catalog has none of that kind. */
async function read(link: SiteLink): Promise<ModsProject | null> {
  try {
    const project = await ipc.modsProject(link.slug);
    return project.kind === link.kind && project.slug === link.slug ? project : null;
  } catch (failure) {
    // The catalog says it has no such project.
    if (isLauncherError(failure) && failure.code === 'INVALID_INPUT') return null;
    throw failure;
  }
}

export function sharedProjectOf(link: SiteLink, again: boolean): Promise<ModsProject | null> {
  const key = `${link.kind}/${link.slug}`;
  const now = Date.now();
  const known = reads.get(key);
  if (!again && known !== undefined && now - known.at < KEEP_MS) return known.project;
  const project = read(link);
  reads.set(key, { at: now, project });
  project.catch(() => {
    if (reads.get(key)?.project === project) reads.delete(key);
  });
  return project;
}
