import { useEffect, useRef, useState, type RefObject } from 'react';
import type { AdEvent, AdSpot, AppSnapshot, ServerAd } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { openReview } from '../reviews/openReview';
import { useServerPlay, vanillaOf } from './useServerPlay';

export { vanillaOf };

const VERSION_KEY = 'serverAd.version.';
/** Half of the ad in sight this long, while the window shows, is a view. */
const SHOWN_AFTER_MS = 1000;
/** The same ad counts again 5 minutes later at the earliest; the core holds to it too. */
const SHOWN_AGAIN_MS = 5 * 60 * 1000;

/** Counts a view or a press for the anonymous statistics: only the
 * ad's number, the event and where the ad was go to the core, and nothing waits on it. */
export function countAd(ad: ServerAd, event: AdEvent, spot: AdSpot | null = null) {
  void ipc.feedServerAdEvent(ad.id, event, spot).catch(() => undefined);
}

/** The ad's place in its place's order, 1 first, as the service gave them. */
export function positionOf(ads: readonly ServerAd[], ad: ServerAd): number | null {
  const at = ads.findIndex((one) => one.id === ad.id);
  return at < 0 ? null : at + 1;
}

/** The version this player picked for an ad before, if the ad still offers it. */
function rememberedVersion(ad: ServerAd): string {
  try {
    const kept = window.localStorage.getItem(VERSION_KEY + ad.id);
    if (kept !== null && ad.versions.includes(kept)) return kept;
  } catch {
    // Storage may be unavailable; the ad's own version is used.
  }
  return ad.version;
}

function rememberVersion(ad: ServerAd, version: string) {
  try {
    if (version === ad.version) window.localStorage.removeItem(VERSION_KEY + ad.id);
    else window.localStorage.setItem(VERSION_KEY + ad.id, version);
  } catch {
    // Not remembered: the next start offers the ad's own version.
  }
}

/**
 * Calls `count` once `target` is half in sight for a second while the window shows. It
 * calls again once the target has left and come back, 5 minutes later at the earliest.
 * `id` names what is counted: a new one starts afresh.
 */
export function useInSight(target: RefObject<HTMLElement | null>, id: string, count: () => void) {
  const counter = useRef(count);
  useEffect(() => {
    counter.current = count;
  });
  useEffect(() => {
    const element = target.current;
    if (element === null || typeof IntersectionObserver === 'undefined') return;
    let inView = false;
    let timer: number | undefined;
    let counted = -Infinity;
    let shown = false;
    const watch = () => {
      window.clearTimeout(timer);
      if (!inView || document.visibilityState !== 'visible') {
        shown = false;
        return;
      }
      if (shown) return;
      timer = window.setTimeout(() => {
        if (Date.now() - counted < SHOWN_AGAIN_MS) return;
        counted = Date.now();
        shown = true;
        counter.current();
      }, SHOWN_AFTER_MS);
    };
    const observer = new IntersectionObserver(
      (entries) => {
        inView = entries.some((entry) => entry.isIntersecting && entry.intersectionRatio >= 0.5);
        watch();
      },
      { threshold: [0, 0.5, 1] },
    );
    observer.observe(element);
    document.addEventListener('visibilitychange', watch);
    return () => {
      window.clearTimeout(timer);
      observer.disconnect();
      document.removeEventListener('visibilitychange', watch);
    };
  }, [target, id]);
}

/**
 * Counts a view of an ad where it is (`spot`): half of `target` in sight for a
 * second while the window shows, again 5 minutes later at the earliest.
 */
export function useAdShown(
  target: RefObject<HTMLElement | null>,
  ad: ServerAd,
  spot: AdSpot | null = null,
) {
  const surface = spot?.surface ?? null;
  const position = spot?.position ?? null;
  useInSight(target, `${ad.id}:${surface ?? ''}:${String(position)}`, () => {
    const where = surface === null ? null : { surface, position };
    void ipc.feedServerAdEvent(ad.id, 'shown', where).catch(() => undefined);
  });
}

/**
 * Play of a server ad, wherever the ad shows: installs the chosen version when
 * no vanilla installation of it is ready, then starts the game straight into the server
 * (`useServerPlay`). Also the chosen version (remembered per ad), copying the address
 * and reporting the ad. Presses are counted for the anonymous statistics.
 */
export function useAdPlay(ad: ServerAd, snapshot: AppSnapshot, spot: AdSpot | null = null) {
  const [version, setVersion] = useState(() => rememberedVersion(ad));
  const [copied, setCopied] = useState(false);
  const player = useServerPlay(snapshot);
  const key = `ad:${ad.id}`;
  const view = player.view(key, version);

  const play = () =>
    player.play(
      {
        key,
        address: ad.address,
        licensed: ad.licensed,
        ad: ad.id,
        count: (event) => {
          countAd(ad, event, spot);
        },
      },
      version,
    );

  /** Plays `choice` from now on, remembered for this ad. */
  const pick = (choice: string) => {
    setVersion(choice);
    rememberVersion(ad, choice);
    player.clearError();
  };

  const copy = () => {
    countAd(ad, 'copy', spot);
    void navigator.clipboard
      .writeText(ad.address)
      .then(() => {
        setCopied(true);
        window.setTimeout(() => {
          setCopied(false);
        }, 1500);
      })
      .catch(() => undefined);
  };

  const report = () => {
    countAd(ad, 'report', spot);
    const id = Number(ad.id);
    // Filled in already: the player only adds what is wrong, if anything.
    openReview({
      kind: 'bug',
      category: 'feed',
      subcategory: 'server_ads',
      ad: Number.isSafeInteger(id) && id > 0 ? id : null,
      subject: strings.feed.serverAd.reportSubject({ name: ad.name }),
      message: strings.feed.serverAd.reportMessage({ name: ad.name, address: ad.address }),
      logs: false,
      complaint: ad.name,
    });
  };

  return {
    version,
    pick,
    play,
    error: view.error,
    working: player.working,
    running: player.running,
    inGame: view.inGame,
    idle: player.idle,
    label: view.label,
    hint: view.hint,
    copy,
    copied,
    report,
  };
}
