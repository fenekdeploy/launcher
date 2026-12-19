import { useEffect, useRef, useState } from 'react';
import { ipc } from '../../lib/ipc';
import { isPngDataUrl } from './textures';

/** Textures asked of the core at once. */
const AT_ONCE = 3;
/** Matches the core's in-memory texture cache cap (skins.rs: 160 entries). */
const MAX_CACHED = 160;

const isHash = (text: string) => /^[0-9a-f]{64}$/.test(text);

/** Verified PNG data URLs kept across tab switches, keyed by SHA-256 hash. */
const cached = new Map<string, string>();
let cacheGeneration = 0;

/** Forgets cached skin/cape texture URLs (tests start afresh). */
export function forgetTextures(): void {
  cacheGeneration += 1;
  cached.clear();
}

function remember(hash: string, url: string): void {
  cached.delete(hash);
  cached.set(hash, url);
  while (cached.size > MAX_CACHED) {
    const oldest = cached.keys().next().value;
    if (oldest === undefined) break;
    cached.delete(oldest);
  }
}

function initialMap(hashes: readonly string[]): Map<string, string> {
  const map = new Map<string, string>();
  for (const hash of hashes) {
    if (!isHash(hash)) continue;
    const hit = cached.get(hash);
    if (hit !== undefined) map.set(hash, hit);
  }
  return map;
}

/**
 * The PNGs of these textures as `data:` URLs, by hash, fetched by the core (which
 * checks each against its hash) a few at a time, in the order given: the tab shown
 * first. '' for one that could not be fetched (asked again when the list changes);
 * none yet for one on its way. A texture the list no longer has is let go.
 */
export function useTextures(hashes: readonly string[]): ReadonlyMap<string, string> {
  const [urls, setUrls] = useState<ReadonlyMap<string, string>>(() => initialMap(hashes));
  const asked = useRef(new Set<string>());
  const wanted = useRef(new Set<string>());
  const mounted = useRef(true);
  const key = [...new Set(hashes.filter(isHash))].join(' ');

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    const list = key === '' ? [] : key.split(' ');
    wanted.current = new Set(list);
    for (const hash of [...asked.current])
      if (!wanted.current.has(hash)) asked.current.delete(hash);
    const hits = initialMap(list);
    // Pictures no longer wanted go too, also when none of the new ones is cached.
    setUrls((old) => {
      if (hits.size === 0 && [...old.keys()].every((h) => wanted.current.has(h))) return old;
      const next = new Map([...old].filter(([h]) => wanted.current.has(h)));
      for (const [h, u] of hits) next.set(h, u);
      return next;
    });
    let live = true;
    const gen = cacheGeneration;
    const queue = list.filter((hash) => !cached.has(hash) && !asked.current.has(hash));
    const next = async (): Promise<void> => {
      const hash = queue.shift();
      if (hash === undefined || !live) return;
      asked.current.add(hash);
      let url = '';
      try {
        const answer: unknown = await ipc.skinsTexture(hash);
        if (isPngDataUrl(answer)) {
          url = answer;
          if (mounted.current && gen === cacheGeneration) remember(hash, url);
        }
      } catch {
        // The card says the picture did not come.
      }
      if (url === '') asked.current.delete(hash);
      if (mounted.current && wanted.current.has(hash)) {
        setUrls((old) => {
          const kept = new Map([...old].filter(([h]) => wanted.current.has(h)));
          // A failure that comes after the same picture came another way leaves it.
          const had = kept.get(hash) ?? cached.get(hash);
          if (url === '' && had !== undefined && had !== '') return kept.set(hash, had);
          return kept.set(hash, url);
        });
      }
      return next();
    };
    for (let i = 0; i < AT_ONCE; i++) void next();
    return () => {
      live = false;
    };
  }, [key]);

  return urls;
}
