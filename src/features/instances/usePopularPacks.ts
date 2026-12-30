import { useEffect, useState } from 'react';
import type { ModsHit } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from './onPhone';
import { popularPacks } from './packsMemory';

/** Modpacks in the list: the column beside the own installation has room for these. */
const SHOWN = 3;

/** Waits before asking again after a failure: the first start's network can come late
 * (the launcher checks it again every 30 seconds while it counts itself offline). */
const RETRY_MS = [2_000, 5_000, 10_000, 20_000, 30_000];

export interface PopularPacksState {
  packs: ModsHit[];
  /** True once every try failed: the catalog cannot be reached now. */
  failed: boolean;
}

/**
 * The catalog's most downloaded modpacks (on a phone, of those that suit it), the last
 * ones found this run at once. A failed search is tried again a few times before it
 * counts as failed.
 */
export function usePopularPacks(): PopularPacksState {
  const [packs, setPacks] = useState<ModsHit[]>(() => popularPacks.last);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = (attempt: number) => {
      ipc
        .modsSearch({
          text: '',
          kind: 'modpack',
          game: null,
          loader: null,
          category: null,
          sort: 'downloads',
          // A phone starts from packs it can play.
          ...(onPhone() ? { fit: 'light' as const } : {}),
          offset: 0,
          limit: SHOWN,
        })
        .then((page) => {
          popularPacks.last = page.hits.slice(0, SHOWN);
          if (!live) return;
          setPacks(popularPacks.last);
          setFailed(popularPacks.last.length === 0);
        })
        .catch(() => {
          if (!live) return;
          const wait = RETRY_MS[attempt];
          if (wait === undefined) {
            // What was found before stays.
            setFailed(true);
            return;
          }
          timer = setTimeout(() => {
            ask(attempt + 1);
          }, wait);
        });
    };
    ask(0);
    return () => {
      live = false;
      if (timer !== undefined) clearTimeout(timer);
    };
  }, []);
  return { packs, failed };
}
