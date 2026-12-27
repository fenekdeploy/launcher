import { type RefObject, useEffect, useState } from 'react';
import type { WorldsMapOf } from '../../lib/contracts';
import { drawMap, drawnMap, mapKey } from './pictures';

/**
 * The map of a save once `element` has come into view (at once where that cannot be
 * told): undefined until it is drawn, null when the save has too little to show.
 * `shown` says whether `element` is on the page yet; a new `version` draws again.
 */
export function useSaveMap(
  of: WorldsMapOf,
  element: RefObject<HTMLElement | null>,
  shown = true,
  version = 0,
): string | null | undefined {
  const key = mapKey(of);
  const [map, setMap] = useState<{ key: string; url: string | null | undefined }>(() => ({
    key,
    url: drawnMap(of),
  }));
  const [seen, setSeen] = useState(() => typeof IntersectionObserver === 'undefined');
  useEffect(() => {
    const node = element.current;
    if (seen || !shown || node === null) return;
    const observer = new IntersectionObserver((records) => {
      if (records.some((record) => record.isIntersecting)) setSeen(true);
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [element, seen, shown]);
  // The save by its parts: a new `of` each render is the same save.
  const [kind, id, save] =
    of.kind === 'save'
      ? (['save', of.instanceId, of.save] as const)
      : (['world', of.world, ''] as const);
  useEffect(() => {
    if (!seen) return;
    let on = true;
    const which: WorldsMapOf =
      kind === 'save' ? { kind, instanceId: id, save } : { kind, world: id };
    void drawMap(which).then((url) => {
      if (on) setMap({ key: mapKey(which), url });
    });
    return () => {
      on = false;
    };
  }, [seen, kind, id, save, version]);
  return map.key === key ? map.url : drawnMap(of);
}
