import { useEffect, useState } from 'react';
import type {
  MonitorCategory,
  MonitorDetails,
  MonitorPage,
  MonitorQuery,
} from '../../../lib/contracts';
import { feedProblem, ipc } from '../../../lib/ipc';

export type Load = 'loading' | 'ready' | 'failed' | 'busy';

/** What was shown last, kept while the launcher runs: the catalog opens again on it
 * at once and asks for it fresh after. */
let lastPage: { key: string; page: MonitorPage } | null = null;
let lastMenu: MonitorCategory[] | null = null;
let lastReleases: string[] | null = null;
const details = new Map<string, MonitorDetails>();
/** Servers opened in full kept at most. */
const MAX_DETAILS = 60;

const keyOf = (query: MonitorQuery) => JSON.stringify(query);

/** One page of the catalog for `query`; the page shown stays while the next loads. */
export function useMonitorPage(query: MonitorQuery, refreshes: number) {
  const key = keyOf(query);
  const [shown, setShown] = useState<{ key: string; at: number; page: MonitorPage } | null>(() =>
    lastPage === null ? null : { ...lastPage, at: 0 },
  );
  const [problem, setProblem] = useState<{ key: string; at: number; state: Load } | null>(null);
  useEffect(() => {
    let live = true;
    ipc
      .monitorPage(JSON.parse(key) as MonitorQuery, refreshes > 0)
      .then((page) => {
        if (!live) return;
        lastPage = { key, page };
        setShown({ key, at: refreshes, page });
      })
      .catch((error: unknown) => {
        if (!live) return;
        const state = feedProblem(error) === 'too_many' ? 'busy' : 'failed';
        setProblem({ key, at: refreshes, state });
      });
    return () => {
      live = false;
    };
  }, [key, refreshes]);
  const state: Load =
    problem !== null && problem.key === key && problem.at === refreshes
      ? problem.state
      : shown !== null && shown.key === key && shown.at === refreshes
        ? 'ready'
        : 'loading';
  return { page: shown?.page ?? null, state };
}

/** The menu with its counts; the fixed menu without counts until it comes. */
export function useMonitorMenu(refreshes: number) {
  const [menu, setMenu] = useState<MonitorCategory[] | null>(lastMenu);
  useEffect(() => {
    let live = true;
    ipc
      .monitorCategories(refreshes > 0)
      .then((found) => {
        lastMenu = found;
        if (live) setMenu(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [refreshes]);
  return menu;
}

/** Every release, newest first, for the version filter. */
export function useReleases() {
  const [releases, setReleases] = useState<string[]>(lastReleases ?? []);
  useEffect(() => {
    if (lastReleases !== null) return;
    let live = true;
    ipc
      .listSupportedVersions(false)
      .then((catalog) => {
        const found = catalog.versions
          .filter((version) => version.versionType === 'release' && version.special == null)
          .map((version) => version.id);
        lastReleases = found;
        if (live) setReleases(found);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  return releases;
}

/** A server opened in full, asked for once it is opened. */
export function useMonitorDetails(id: string | null) {
  const [found, setFound] = useState<{ id: string; details: MonitorDetails } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (id === null || details.has(id)) return;
    let live = true;
    ipc
      .monitorServer(id)
      .then((server) => {
        if (details.size >= MAX_DETAILS) {
          const oldest = details.keys().next().value;
          if (oldest !== undefined) details.delete(oldest);
        }
        details.set(id, server);
        if (live) setFound({ id, details: server });
      })
      .catch(() => {
        if (live) setFailed(id);
      });
    return () => {
      live = false;
    };
  }, [id]);
  if (id === null) return { details: null, failed: false };
  const kept = details.get(id) ?? (found?.id === id ? found.details : null);
  return { details: kept, failed: kept === null && failed === id };
}

/** Forgets what was kept; for tests. */
export function forgetMonitor() {
  lastPage = null;
  lastMenu = null;
  lastReleases = null;
  details.clear();
}
