import { useEffect, useState } from 'react';
import type { BisectStatus } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

const IDLE: BisectStatus = { state: 'idle' };

/**
 * The crash search of an installation: asked once, then kept current by
 * `bisect_changed`. Idle while nothing is known.
 */
export function useBisect(instanceId: string | null): BisectStatus {
  const [shown, setShown] = useState<{ id: string; status: BisectStatus } | null>(null);
  useEffect(() => {
    if (instanceId === null) return;
    let live = true;
    const stop = ipc.onBisectChanged((event) => {
      if (live && event.instanceId === instanceId)
        setShown({ id: instanceId, status: event.status });
    });
    ipc
      .bisectStatus(instanceId)
      .then((answer: unknown) => {
        // A core without searches answers nothing; an event that came first is newer.
        if (live && typeof answer === 'object' && answer !== null && 'state' in answer) {
          const status = answer as BisectStatus;
          setShown((current) =>
            current !== null && current.id === instanceId ? current : { id: instanceId, status },
          );
        }
      })
      .catch(() => {
        // Unknown: nothing is shown, the crash window stays.
      });
    return () => {
      live = false;
      stop();
    };
  }, [instanceId]);
  return shown !== null && shown.id === instanceId ? shown.status : IDLE;
}
