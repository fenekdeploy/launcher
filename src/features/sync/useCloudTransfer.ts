import { useEffect, useRef, useState } from 'react';
import type { SyncTransfer, SyncView } from '../../lib/contracts';
import { ipc, onSyncTransfer } from '../../lib/ipc';
import { RateMeter } from './rate';

/** The world on its way to or from the cloud now, with its bytes a second. */
export function useCloudTransfer(): { transfer: SyncTransfer | null; rate: number | null } {
  const [transfer, setTransfer] = useState<SyncTransfer | null>(null);
  const [rate, setRate] = useState<number | null>(null);
  const meter = useRef(new RateMeter());
  useEffect(() => {
    let live = true;
    const stop = onSyncTransfer((next) => {
      if (!live) return;
      setTransfer(next);
      if (next === null) {
        meter.current.reset();
        setRate(null);
      } else {
        setRate(meter.current.add(next.bytes));
      }
    });
    ipc
      .syncState()
      .then((view) => {
        if (live) setTransfer((now) => now ?? (view as SyncView | null)?.transfer ?? null);
      })
      .catch(() => {
        // Sync off or not there: nothing goes to a cloud.
      });
    return () => {
      live = false;
      stop();
    };
  }, []);
  return { transfer, rate };
}
