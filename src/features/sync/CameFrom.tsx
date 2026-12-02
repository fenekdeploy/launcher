import { useEffect, useState } from 'react';
import { Notice } from '../../components/Notice';
import type { SyncView } from '../../lib/contracts';
import { ipc, onSyncState } from '../../lib/ipc';
import { isolate, strings } from '../../lib/strings';

/**
 * "Came from": on an installation another device's recipe made here, until it
 * is first played. Names the device while the account still lists it.
 */
export function CameFrom({ instanceId, played }: { instanceId: string; played: boolean }) {
  const [view, setView] = useState<SyncView | null>(null);

  useEffect(() => {
    let live = true;
    void ipc
      .syncState()
      .then((v) => {
        if (live) setView(v);
      })
      .catch(() => undefined);
    const stop = onSyncState((v) => {
      setView(v);
    });
    return () => {
      live = false;
      stop();
    };
  }, []);

  if (played || view === null || !view.on) return null;
  const from = view.came[instanceId];
  if (from === undefined) return null;
  const t = strings.sync;
  const device = view.devices.find((d) => d.id === from);
  const title =
    device === undefined
      ? t.cameFromElsewhere
      : device.kind === 'phone'
        ? t.cameFromPhone({ name: isolate(device.name) })
        : t.cameFromPc({ name: isolate(device.name) });
  return (
    <Notice tone="info" dismissKey={`sync.cameFrom:${instanceId}`}>
      <p>
        <strong>{title}</strong>
      </p>
      <p>{t.cameFiles}</p>
      <p>{t.cameOwn}</p>
    </Notice>
  );
}
