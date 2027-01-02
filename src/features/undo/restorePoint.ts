import { useEffect, useState } from 'react';
import type { ModsRestorePoint } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale } from '../../lib/strings';

const listeners = new Set<(instanceId: string) => void>();

/** A change or "Put back as it was" touched the installation's point. */
export function pointChanged(instanceId: string): void {
  for (const listener of listeners) listener(instanceId);
}

/**
 * The point "Put back as it was" goes back to for an installation, asked again when
 * `again` changes (a game ended, an operation finished) or a change touched it.
 */
export function useRestorePoint(
  instanceId: string,
  again: unknown = null,
): ModsRestorePoint | null {
  const [found, setFound] = useState<{ id: string; point: ModsRestorePoint | null } | null>(null);
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    const listener = (id: string) => {
      if (id === instanceId) setAsked((n) => n + 1);
    };
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, [instanceId]);
  useEffect(() => {
    let live = true;
    ipc
      .modsRestorePoint(instanceId)
      .then((point) => {
        // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- the core may answer with nothing
        if (live) setFound({ id: instanceId, point: point ?? null });
      })
      .catch(() => {
        if (live) setFound({ id: instanceId, point: null });
      });
    return () => {
      live = false;
    };
  }, [instanceId, again, asked]);
  return found?.id === instanceId ? found.point : null;
}

/** A point's time (seconds) as "12 Nov, 18:40". */
export function pointDate(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString(numberLocale(), {
    day: 'numeric',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  });
}
