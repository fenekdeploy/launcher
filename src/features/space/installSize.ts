// What installing would add to the disk, before the install. Read again for
// each installation and after "Not enough space" closes, since room may have changed.
import { useEffect, useState } from 'react';
import type { InstallSize } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { useSpace } from './spaceStore';

/** One question per installation and window closing, shared by the places that show it. */
const asked = new Map<string, Promise<InstallSize>>();

function ask(instanceId: string, epoch: number): Promise<InstallSize> {
  const key = `${instanceId}:${String(epoch)}`;
  let answer = asked.get(key);
  if (answer === undefined) {
    if (asked.size > 64) asked.clear();
    answer = ipc.spaceInstallSize(instanceId);
    asked.set(key, answer);
    answer.catch(() => asked.delete(key));
  }
  return answer;
}

/** The size for a not yet installed installation; null while counting or when not asked. */
export function useInstallSize(instanceId: string, wanted: boolean): InstallSize | null {
  const { epoch } = useSpace();
  const [size, setSize] = useState<{ id: string; size: InstallSize } | null>(null);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    ask(instanceId, epoch).then(
      (answer) => {
        if (live) setSize({ id: instanceId, size: answer });
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [instanceId, wanted, epoch]);
  return wanted && size?.id === instanceId ? size.size : null;
}

/** True when the install would stop on a full disk. */
export function tooBig(size: InstallSize | null): boolean {
  return size !== null && size.need !== null && size.free !== null && size.need > size.free;
}
