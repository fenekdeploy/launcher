import { useEffect, useState } from 'react';
import type { MonitorBuildFacts, ServerBuild } from '../../../lib/contracts';
import { ipc } from '../../../lib/ipc';

/** What each build downloads now, by its number; empty while asked or unknown. */
export type BuildFacts = Partial<Record<number, MonitorBuildFacts>>;

/** The version, mods and size of each build of a server, from the core. */
export function useBuildFacts(
  serverId: string,
  builds: readonly Pick<ServerBuild, 'n' | 'source' | 'version'>[],
): BuildFacts {
  const [facts, setFacts] = useState<{ id: string; facts: BuildFacts } | null>(null);
  const shape = builds
    .map((build) => `${String(build.n)}:${build.source}:${build.version ?? ''}`)
    .join(' ');
  useEffect(() => {
    if (shape === '') return;
    let alive = true;
    ipc
      .monitorBuildFacts(serverId)
      .then((found) => {
        if (alive)
          setFacts({ id: serverId, facts: Object.fromEntries(found.map((f) => [f.n, f])) });
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [serverId, shape]);
  return facts?.id === serverId ? facts.facts : {};
}

/**
 * The build Play advises: the server's main one, or on a computer with little memory
 * its build for such computers.
 */
export function advisedBuild(builds: readonly ServerBuild[], lowMemory: boolean) {
  const main = builds.find((build) => build.main) ?? builds[0];
  if (!lowMemory) return main;
  return builds.find((build) => build.weak) ?? main;
}
