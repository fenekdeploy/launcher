import { useCallback, useEffect, useState } from 'react';
import type { AppInfo } from '../lib/contracts';
import { describeIpcError, ipc } from '../lib/ipc';

export type AppInfoState =
  { status: 'loading' } | { status: 'ready'; info: AppInfo } | { status: 'error'; message: string };

let cached: AppInfo | null = null;
let inflight: Promise<AppInfo> | null = null;
let generation = 0;

/** Forgets cached build information (tests start afresh). */
export function forgetAppInfo(): void {
  generation += 1;
  cached = null;
  inflight = null;
}

function fetchAppInfo(force: boolean): Promise<AppInfo> {
  if (!force && cached !== null) return Promise.resolve(cached);
  if (!force && inflight !== null) return inflight;
  const gen = generation;
  const request = ipc
    .getAppInfo()
    .then((info) => {
      if (gen === generation) cached = info;
      return info;
    })
    .finally(() => {
      if (inflight === request) inflight = null;
    });
  inflight = request;
  return request;
}

/** Loads the Rust core's build information once per run and exposes a retry action. */
export function useAppInfo(): { state: AppInfoState; reload: () => void } {
  const [state, setState] = useState<AppInfoState>(() =>
    cached === null ? { status: 'loading' } : { status: 'ready', info: cached },
  );
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (attempt === 0 && cached !== null) return;
    let active = true;
    fetchAppInfo(attempt > 0).then(
      (info) => {
        if (active) setState({ status: 'ready', info });
      },
      (error: unknown) => {
        if (active) setState({ status: 'error', message: describeIpcError(error) });
      },
    );
    return () => {
      active = false;
    };
  }, [attempt]);

  const reload = useCallback(() => {
    cached = null;
    setState({ status: 'loading' });
    setAttempt((value) => value + 1);
  }, []);

  const currentState: AppInfoState =
    attempt === 0 && cached !== null ? { status: 'ready', info: cached } : state;
  return { state: currentState, reload };
}
