import { useCallback, useEffect, useState } from 'react';
import type { HomeEvent, HomeState } from '../../lib/contracts';
import { ipc, onTransferHome } from '../../lib/ipc';

/**
 * What the page shows of an installation and a remembered phone or computer
 * (stage 7): on the phone the computer it came from and the worlds that wait for the
 * home network, on both what moves between them now.
 */
export function useHomeState(instanceId: string): {
  home: HomeState | null;
  refresh: () => void;
} {
  // Kept with its installation: another one's state never shows.
  const [kept, setKept] = useState<{ id: string; home: HomeState | null } | null>(null);
  const refresh = useCallback(() => {
    ipc
      .transferHomeState(instanceId)
      .then((state) => {
        const sure = state as Partial<HomeState> | null;
        setKept({ id: instanceId, home: Array.isArray(sure?.waiting) ? state : null });
      })
      .catch(() => {
        setKept({ id: instanceId, home: null });
      });
  }, [instanceId]);
  useEffect(() => {
    refresh();
  }, [refresh]);
  useEffect(
    () =>
      onTransferHome((event: HomeEvent) => {
        if (event.instanceId !== instanceId) return;
        if (event.phase === 'running') {
          setKept((was) => {
            const now = was?.id === instanceId ? was.home : null;
            return {
              id: instanceId,
              home:
                now === null ? { computer: null, waiting: [], now: event } : { ...now, now: event },
            };
          });
        } else {
          refresh();
        }
      }),
    [instanceId, refresh],
  );
  return { home: kept?.id === instanceId ? kept.home : null, refresh };
}
