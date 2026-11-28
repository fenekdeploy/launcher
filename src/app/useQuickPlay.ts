import { useEffect, useRef, useState } from 'react';
import type { AppSnapshot } from '../lib/contracts';
import { describeIpcError, ipc } from '../lib/ipc';
import { playerReady } from '../lib/launchCheck';
import { installationOf } from '../features/feed/installations';
import type { LaunchRequest } from './LaunchBar';

export interface QuickPlay {
  /** Plays this game version: see `useQuickPlay`. */
  play: (version: string) => void;
  pending: boolean;
  error: string | null;
}

/**
 * Play on a game version before there is an installation of it (the empty
 * Installations screen and the launch bar under it): a plain installation of the
 * version is made, or the one there is taken, and chosen; the launch bar then runs
 * its main action, Install or Play, where its progress and errors show; an install
 * started so is followed by Play once it is ready. With nobody set to play, Accounts
 * opens first and nothing is made.
 */
export function useQuickPlay(
  snapshot: AppSnapshot | null,
  choose: (instanceId: string) => Promise<boolean>,
  request: (request: LaunchRequest) => void,
): QuickPlay {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  /** The installation to start once its install is done. */
  const [waiting, setWaiting] = useState<string | null>(null);
  /** Its install was seen running, so its end is its result. */
  const seen = useRef(false);

  const play = (version: string) => {
    if (snapshot === null || pending) return;
    const plain = snapshot.instances.filter((instance) => instance.loader === null);
    const found = installationOf(plain, version);
    if (!playerReady(found?.id ?? null)) return;
    setPending(true);
    setError(null);
    void (async () => {
      try {
        const id =
          found?.id ??
          (await ipc.createInstance({ displayName: version, versionId: version, loader: null })).id;
        if (!(await choose(id))) return;
        request({ instanceId: id, at: Date.now() });
        if (found?.health !== 'ready') {
          seen.current = false;
          setWaiting(id);
        }
      } catch (failure) {
        setError(describeIpcError(failure));
      } finally {
        setPending(false);
      }
    })();
  };

  const instance =
    waiting === null ? null : (snapshot?.instances.find((i) => i.id === waiting) ?? null);
  const installing =
    waiting !== null &&
    snapshot !== null &&
    (snapshot.activeOperation?.instanceId === waiting ||
      snapshot.queue.some((queued) => queued.instanceId === waiting));
  useEffect(() => {
    if (waiting === null) return;
    if (installing) {
      seen.current = true;
      return;
    }
    if (!seen.current) return;
    // The install ended: Play when it made the installation ready; its failure
    // shows in the launch bar.
    setWaiting(null);
    if (instance?.health === 'ready') request({ instanceId: waiting, at: Date.now() });
  }, [waiting, installing, instance?.health, request]);

  return { play, pending, error };
}

/** The latest release in the version list, asked while `wanted`; null until known. */
export function useLatestRelease(wanted: boolean): string | null {
  const [latest, setLatest] = useState<string | null>(null);
  useEffect(() => {
    if (!wanted || latest !== null) return;
    let on = true;
    ipc
      .listSupportedVersions(false)
      .then((view) => {
        if (on) setLatest(view.latestRelease);
      })
      // Without it the bar offers Installations, as before.
      .catch(() => undefined);
    return () => {
      on = false;
    };
  }, [wanted, latest]);
  return latest;
}
