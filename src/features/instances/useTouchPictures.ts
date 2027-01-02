import { useEffect, useMemo, useState } from 'react';
import type { TouchItem, TouchLayoutFile, TouchPictures } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from './onPhone';
import { placeLayout, SCREEN } from './touchPlace';

/** The pictures of `layouts` as the game screen of `instanceId` shows them on this phone;
 * elsewhere, on a usual phone. */
export function useTouchPictures(
  instanceId: string | null,
  layouts: readonly TouchLayoutFile[],
): { width: number; height: number; pictures: readonly (readonly TouchItem[] | null)[] } {
  const key = JSON.stringify([instanceId, layouts]);
  const [told, setTold] = useState<{ key: string; got: TouchPictures | null } | null>(null);
  useEffect(() => {
    const [id, wanted] = JSON.parse(key) as [string | null, TouchLayoutFile[]];
    if (!onPhone() || wanted.length === 0) return;
    let live = true;
    ipc
      .touchPictures(id, wanted)
      .then((got) => {
        if (live) setTold({ key, got });
      })
      .catch(() => {
        if (live) setTold({ key, got: null });
      });
    return () => {
      live = false;
    };
  }, [key]);
  return useMemo(() => {
    const wanted = (JSON.parse(key) as [string | null, TouchLayoutFile[]])[1];
    const waits = onPhone() && told?.key !== key;
    const got = told?.key === key ? told.got : null;
    if (got !== null && got.pictures.length === wanted.length) return got;
    return { ...SCREEN, pictures: wanted.map((one) => (waits ? null : placeLayout(one))) };
  }, [key, told]);
}
