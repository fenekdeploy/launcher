import { useEffect, useState } from 'react';
import { launcherName } from '../../app/guide';
import { wayWords } from '../../app/guideWords';
import type { FenekShot, FenekWay } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** The way to a screen, once the core found it: null until then, and for one this
 * launcher does not show. */
export function useWay(shot: FenekShot | null): FenekWay | null {
  const [found, setFound] = useState<{ place: string; way: FenekWay | null } | null>(null);
  const screen = shot?.screen;
  const ring = shot?.ring;
  useEffect(() => {
    if (screen === undefined || ring === undefined) return undefined;
    let live = true;
    ipc.fenekShowWay({ screen, ring }).then(
      (way) => {
        if (live) setFound({ place: `${screen}/${ring}`, way });
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [screen, ring]);
  return found !== null && found.place === `${screen ?? ''}/${ring ?? ''}` ? found.way : null;
}

/** The last step of the way and the part it rings, in the launcher's words. */
export function placeWords(way: FenekWay): string[] {
  const words = wayWords(way.open, way.ring, launcherName);
  return [words.path.at(-1), words.part].filter(
    (w, i, all): w is string => typeof w === 'string' && all.indexOf(w) === i,
  );
}
