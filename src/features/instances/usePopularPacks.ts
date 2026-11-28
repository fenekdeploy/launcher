import { useEffect, useState } from 'react';
import type { ModsHit } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { popularPacks } from './packsMemory';

/** Modpacks in the list: the column beside the own installation has room for these. */
const SHOWN = 3;

/**
 * The catalog's most downloaded modpacks, the last ones found this run at once; an
 * empty list while the catalog cannot be reached or has none.
 */
export function usePopularPacks(): ModsHit[] {
  const [packs, setPacks] = useState<ModsHit[]>(() => popularPacks.last);
  useEffect(() => {
    let live = true;
    ipc
      .modsSearch({
        text: '',
        kind: 'modpack',
        game: null,
        loader: null,
        category: null,
        sort: 'downloads',
        offset: 0,
        limit: SHOWN,
      })
      .then((page) => {
        popularPacks.last = page.hits.slice(0, SHOWN);
        if (live) setPacks(popularPacks.last);
      })
      // Offline or the catalog is down: what was found before stays, or nothing.
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  return packs;
}
