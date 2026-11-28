import { useSyncExternalStore } from 'react';
import { validServerAddress } from '../../lib/serverAddress';

/**
 * Catalog servers the player joins at once from a link or a shortcut: after
 * "Join right away from now on" in the window that asks, the next link to play counts down
 * three seconds with Cancel instead of asking. Each keeps the build it was given for,
 * so a link to another build still asks. Settings → General lists them, removes one
 * and turns "Always ask" on, which asks for all. Kept in this computer's
 * browser storage, at most MAX_TRUSTED; a storage that cannot be read or written keeps
 * them for this run only.
 */
export interface Trusted {
  /** The catalog server's number. */
  server: string;
  /** The build's number on its card, 1 to 4. */
  build: number;
  name: string;
  buildName: string;
  address: string;
  /** Unix milliseconds it was given; the newest is shown first. */
  added: number;
}

const KEY = 'servers.trusted';
const ASK_KEY = 'servers.trusted.ask';
export const MAX_TRUSTED = 50;
const NAME_MAX = 64;
/** A catalog server's number. */
const NUMBER = /^[1-9][0-9]{0,11}$/;

/** A name as shown: control and direction marks dropped, cut to a sane length. */
function cleanName(name: string): string {
  return (
    name
      // eslint-disable-next-line no-control-regex
      .replace(/[\u0000-\u001f\u007f-\u009f‎‏‪-‮⁦-⁩]/g, '')
      .trim()
      .slice(0, NAME_MAX)
  );
}

/** One kept entry, or null when it is not one we wrote. */
export function trustedOf(raw: unknown): Trusted | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const { server, build, name, buildName, address, added } = raw as Record<string, unknown>;
  if (
    typeof server !== 'string' ||
    !NUMBER.test(server) ||
    typeof build !== 'number' ||
    !Number.isInteger(build) ||
    build < 1 ||
    build > 4 ||
    typeof name !== 'string' ||
    typeof buildName !== 'string' ||
    typeof address !== 'string' ||
    address.length > 512 ||
    !validServerAddress(address)
  )
    return null;
  const shown = cleanName(name);
  const shownBuild = cleanName(buildName);
  if (shown === '' || shownBuild === '') return null;
  const when = typeof added === 'number' && Number.isFinite(added) && added > 0 ? added : 0;
  return { server, build, name: shown, buildName: shownBuild, address, added: when };
}

interface Kept {
  list: Trusted[];
  ask: boolean;
}

let memory: Kept | null = null;
const listeners = new Set<() => void>();

function read(): Kept {
  if (memory !== null) return memory;
  const list: Trusted[] = [];
  let ask = false;
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    if (Array.isArray(raw)) {
      // Bounded: a storage someone filled is not read to its end.
      for (const item of raw.slice(0, MAX_TRUSTED * 2)) {
        if (list.length >= MAX_TRUSTED) break;
        const one = trustedOf(item);
        if (one !== null && !list.some((kept) => kept.server === one.server)) list.push(one);
      }
    }
    ask = localStorage.getItem(ASK_KEY) === '1';
  } catch {
    // Unreadable: none kept.
  }
  memory = { list, ask };
  return memory;
}

function write(next: Kept) {
  memory = next;
  try {
    localStorage.setItem(KEY, JSON.stringify(next.list));
    if (next.ask) localStorage.setItem(ASK_KEY, '1');
    else localStorage.removeItem(ASK_KEY);
  } catch {
    // Kept for this run.
  }
  for (const listener of listeners) listener();
}

/**
 * The build a link to `server` joins at once with: the trusted one when the link
 * names none or names it; null when it asks.
 */
export function trustedBuild(server: string, build: number | null): number | null {
  const kept = read();
  if (kept.ask) return null;
  const one = kept.list.find((item) => item.server === server);
  if (one === undefined || (build !== null && build !== one.build)) return null;
  return one.build;
}

/** The server is joined at once with this build from now on; false when the list is full. */
export function trust(entry: Omit<Trusted, 'added'>): boolean {
  const kept = read();
  const one = trustedOf({ ...entry, added: Date.now() });
  if (one === null) return false;
  const others = kept.list.filter((item) => item.server !== one.server);
  if (others.length >= MAX_TRUSTED) return false;
  write({ ...kept, list: [one, ...others] });
  return true;
}

export function untrust(server: string) {
  const kept = read();
  if (!kept.list.some((item) => item.server === server)) return;
  write({ ...kept, list: kept.list.filter((item) => item.server !== server) });
}

/** "Always ask": no link joins at once, the list stays. */
export function setAlwaysAsk(ask: boolean) {
  const kept = read();
  if (kept.ask !== ask) write({ ...kept, ask });
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  // Another window of the launcher changed them.
  const onStorage = (event: StorageEvent) => {
    if (event.key !== KEY && event.key !== ASK_KEY) return;
    memory = null;
    listener();
  };
  window.addEventListener('storage', onStorage);
  return () => {
    listeners.delete(listener);
    window.removeEventListener('storage', onStorage);
  };
}

/** The trusted servers, newest first, and "Always ask"; renders again on a change. */
export function useTrusted(): { list: readonly Trusted[]; ask: boolean } {
  return useSyncExternalStore(subscribe, read, read);
}

/** For tests: none kept. */
export function forgetTrusted() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
    localStorage.removeItem(ASK_KEY);
  } catch {
    // Nothing kept.
  }
}
