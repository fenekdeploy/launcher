import { useEffect, useState } from 'react';
import type { AdPlace, ServerAd } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

const NONE: ServerAd[] = [];
/** Matches the core's 30 s freshness window so tab switches reuse prefetched/recent ads. */
const FRESH_MS = 30_000;

/** The ads each place had last this run and when they were read. */
const last = new Map<AdPlace, { ads: ServerAd[]; at: number }>();

/** Places asked for ahead of their screen, while that answer is awaited. */
const asking = new Map<AdPlace, Promise<void>>();

/** Forgets the ads read this run (tests start afresh). */
export function forgetServerAds() {
  last.clear();
  asking.clear();
}

/**
 * Asks for a place's ads once ahead of its screen, so the screen opens with them and
 * nothing moves when they come. A failure is let go: the
 * screen asks again itself.
 */
export function prefetchServerAds(place: AdPlace): void {
  const existing = last.get(place);
  if ((existing !== undefined && Date.now() - existing.at < FRESH_MS) || asking.has(place)) return;
  const req = ipc
    .feedServerAds(place, false)
    .then((view) => {
      last.set(place, { ads: view.ads, at: Date.now() });
    })
    .catch(() => undefined)
    .finally(() => {
      if (asking.get(place) === req) asking.delete(place);
    });
  asking.set(place, req);
}

/** The ads of `place` read before that have not ended yet. */
function remembered(place: AdPlace, count: number): ServerAd[] | null {
  const known = last.get(place);
  if (known === undefined) return null;
  const now = Date.now();
  return known.ads.filter((ad) => ad.endsAt * 1000 > now).slice(0, count);
}

/**
 * The server ads of a place: at most `count`, the service's first, each
 * leaving the moment it ends. None while they are asked, when none show, or when
 * the service cannot be reached, and none asked while `asked` is false. A new
 * `refreshes` asks the service again.
 */
export function useServerAds(
  place: AdPlace,
  count: number,
  refreshes = 0,
  asked = true,
): ServerAd[] {
  return useServerAdsState(place, count, refreshes, asked).ads;
}

/** Where asking for a place's ads stands: still asked, answered, or not reachable. */
export type AdsState = 'loading' | 'ready' | 'failed';

/** The same ads, with where asking for them stands (a place that keeps their room). */
export function useServerAdsState(
  place: AdPlace,
  count: number,
  refreshes = 0,
  asked = true,
): { ads: ServerAd[]; state: AdsState } {
  const [loaded, setLoaded] = useState<{
    place: AdPlace;
    count: number;
    ads: ServerAd[];
    state: AdsState;
  } | null>(() => {
    const known = remembered(place, count);
    return known === null ? null : { place, count, ads: known, state: 'ready' };
  });

  useEffect(() => {
    if (!asked) return;
    const cached = last.get(place);
    if (refreshes === 0 && cached !== undefined && Date.now() - cached.at < FRESH_MS) {
      return;
    }
    let on = true;
    const ask = () => {
      ipc
        .feedServerAds(place, refreshes > 0)
        .then((view) => {
          last.set(place, { ads: view.ads, at: Date.now() });
          if (!on) return;
          setLoaded({ place, count, ads: remembered(place, count) ?? [], state: 'ready' });
        })
        .catch(() => {
          if (!on) return;
          setLoaded({ place, count, ads: [], state: 'failed' });
        });
    };
    const inflight = refreshes === 0 ? asking.get(place) : undefined;
    if (inflight === undefined) {
      ask();
    } else {
      // A prefetch that failed left nothing new, only what an earlier read left: the
      // screen asks itself.
      void inflight.then(() => {
        if (!on) return;
        const known = last.get(place);
        const fresh =
          known !== undefined && Date.now() - known.at < FRESH_MS ? remembered(place, count) : null;
        if (fresh !== null) {
          setLoaded({ place, count, ads: fresh, state: 'ready' });
        } else {
          ask();
        }
      });
    }
    return () => {
      on = false;
    };
  }, [place, count, refreshes, asked]);

  const current =
    loaded !== null && loaded.place === place && loaded.count === count
      ? { ads: loaded.ads, state: loaded.state }
      : (() => {
          const known = remembered(place, count);
          return known === null
            ? { ads: NONE, state: 'loading' as AdsState }
            : { ads: known, state: 'ready' as AdsState };
        })();

  const firstEnd =
    current.ads.length > 0 ? Math.min(...current.ads.map((ad) => ad.endsAt * 1000)) : null;

  // The first to end leaves then; the timer starts again for the next.
  useEffect(() => {
    if (firstEnd === null) return;
    const left = Math.max(0, Math.min(firstEnd - Date.now(), 2 ** 31 - 1));
    const timer = window.setTimeout(() => {
      setLoaded((shown) => {
        const base =
          shown !== null && shown.place === place && shown.count === count
            ? shown.ads
            : (remembered(place, count) ?? []);
        const live = base.filter((ad) => ad.endsAt * 1000 > Date.now());
        if (
          shown !== null &&
          shown.place === place &&
          shown.count === count &&
          live.length === shown.ads.length
        ) {
          return shown;
        }
        return { place, count, ads: live, state: 'ready' };
      });
    }, left);
    return () => {
      window.clearTimeout(timer);
    };
  }, [firstEnd, place, count]);

  return asked ? current : { ads: NONE, state: 'ready' };
}
