import { useEffect, useState } from 'react';
import type { TouchFound } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** What the core reads in a message's code: undefined while it reads, null when damaged. */
export function useTouchCode(code: string): TouchFound | null | undefined {
  const [read, setRead] = useState<{ code: string; found: TouchFound | null } | null>(null);
  useEffect(() => {
    let live = true;
    ipc
      .readTouchCode(code)
      .then((found) => {
        if (live) setRead({ code, found });
      })
      .catch(() => {
        if (live) setRead({ code, found: null });
      });
    return () => {
      live = false;
    };
  }, [code]);
  return read?.code === code ? read.found : undefined;
}
