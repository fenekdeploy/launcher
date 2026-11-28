import { useEffect, useState } from 'react';
import type { InstanceSummary, Screenshot, UserData } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** What the game folder holds and the newest screenshots; null while not known. */
export function useInstanceData(instance: InstanceSummary) {
  const [data, setData] = useState<{ key: string; value: UserData } | null>(null);
  const [shots, setShots] = useState<{ key: string; value: Screenshot[] } | null>(null);
  // Read again after a game or an install, which add worlds, screenshots and files.
  const key = `${instance.id}:${instance.lastPlayedAt ?? ''}:${instance.health}`;
  useEffect(() => {
    let live = true;
    const id = key.slice(0, key.indexOf(':'));
    ipc
      .inspectInstance(id)
      .then((value) => {
        if (live) setData({ key, value });
      })
      // Not readable now (the folder is gone, the core is busy): the facts say less.
      .catch(() => undefined);
    ipc
      .listScreenshots()
      .then((gallery) => {
        const own = gallery.installations.find((entry) => entry.instanceId === id);
        if (live) setShots({ key, value: own?.screenshots ?? [] });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [key]);
  return {
    data: data?.key === key ? data.value : null,
    shots: shots?.key === key ? shots.value : null,
  };
}
