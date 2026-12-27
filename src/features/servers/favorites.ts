import { useSyncExternalStore } from 'react';
import { validServerAddress } from '../../lib/serverAddress';
import { sharedNumber, sharedServerOf, type SharedServer } from '../../lib/serverShare';
import {
  addGameServer,
  gameKey,
  gameServerAt,
  onGameServers,
  removeGameServer,
} from './gameServers';

/**
 * The player's favourite servers: marked with the bookmark
 * beside Copy and Share, shown by "Favourites" in the Servers tab. Kept in this
 * computer's browser storage by the server's number (the catalog's, or an ad's) with
 * the name and address it had, so a server whose ad ended is still found. At most
 * MAX_FAVORITES; a storage that cannot be read or written keeps them for this run only.
 */
export interface Favorite {
  server: SharedServer;
  name: string;
  /** What Play joins: `host`, `host:port` or `[IPv6]:port`, from 26.4 with a code. */
  address: string;
  /** Unix milliseconds it was marked; the newest is shown first. */
  added: number;
  /**
   * In the game's shared server list too: taken out there, it leaves the
   * favourites. False when the full list could not take it; absent until linked.
   */
  inGame?: boolean;
}

const KEY = 'servers.favorites';
export const MAX_FAVORITES = 100;
const NAME_MAX = 64;

/** A name as shown: control and direction marks dropped, cut to a sane length. */
function cleanName(name: string): string {
  return (
    name
      // eslint-disable-next-line no-control-regex
      .replace(/[\u0000-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, '')
      .trim()
      .slice(0, NAME_MAX)
  );
}

/** One kept entry, or null when it is not one we wrote. */
export function favoriteOf(raw: unknown): Favorite | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const { number, name, address, added, inGame } = raw as Record<string, unknown>;
  if (typeof number !== 'string' || typeof name !== 'string' || typeof address !== 'string')
    return null;
  const server = sharedServerOf(number);
  const shown = cleanName(name);
  if (server === null || shown === '' || address.length > 512 || !validServerAddress(address))
    return null;
  const when = typeof added === 'number' && Number.isFinite(added) && added > 0 ? added : 0;
  const favorite: Favorite = { server, name: shown, address, added: when };
  if (typeof inGame === 'boolean') favorite.inGame = inGame;
  return favorite;
}

let memory: Favorite[] | null = null;
const listeners = new Set<() => void>();

function read(): Favorite[] {
  if (memory !== null) return memory;
  const kept: Favorite[] = [];
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    if (Array.isArray(raw)) {
      // Bounded: a storage someone filled is not read to its end.
      for (const item of raw.slice(0, MAX_FAVORITES * 2)) {
        if (kept.length >= MAX_FAVORITES) break;
        const favorite = favoriteOf(item);
        if (favorite !== null && !kept.some((one) => same(one.server, favorite.server))) {
          kept.push(favorite);
        }
      }
    }
  } catch {
    // Unreadable: none kept.
  }
  memory = kept;
  return kept;
}

function write(next: Favorite[]) {
  memory = next;
  try {
    localStorage.setItem(
      KEY,
      JSON.stringify(
        next.map((one) => ({
          number: sharedNumber(one.server),
          name: one.name,
          address: one.address,
          added: one.added,
          ...(one.inGame === undefined ? {} : { inGame: one.inGame }),
        })),
      ),
    );
  } catch {
    // Kept for this run.
  }
  for (const listener of listeners) listener();
}

function same(a: SharedServer, b: SharedServer): boolean {
  return a.kind === b.kind && a.id === b.id;
}

export function favorites(): readonly Favorite[] {
  return read();
}

export function isFavorite(server: SharedServer): boolean {
  return read().some((one) => same(one.server, server));
}

/**
 * Marks the server, newest first; false when the list is full. A server marked again
 * keeps its place.
 */
export function addFavorite(server: SharedServer, name: string, address: string): boolean {
  const kept = read();
  if (kept.some((one) => same(one.server, server))) return true;
  const favorite = favoriteOf({ number: sharedNumber(server), name, address, added: Date.now() });
  if (favorite === null || kept.length >= MAX_FAVORITES) return false;
  write([favorite, ...kept]);
  link(favorite);
  return true;
}

/** Takes the bookmark off, and the server out of the game's list with it. */
export function removeFavorite(server: SharedServer) {
  const one = read().find((favorite) => same(favorite.server, server));
  if (one === undefined) return;
  drop(server);
  // Another bookmark of the same address (an ad and the catalog's row of one
  // server) keeps the game's entry.
  const shared = read().some((other) => gameKey(other.address) === gameKey(one.address));
  if (one.inGame === true && !shared) {
    void removeGameServer(gameServerAt(one.address)?.address ?? one.address);
  }
}

function drop(server: SharedServer) {
  const kept = read();
  if (!kept.some((one) => same(one.server, server))) return;
  write(kept.filter((one) => !same(one.server, server)));
}

function mark(server: SharedServer, inGame: boolean) {
  const kept = read();
  if (!kept.some((one) => same(one.server, server) && one.inGame !== inGame)) return;
  write(kept.map((one) => (same(one.server, server) ? { ...one, inGame } : one)));
}

/** Favourites being added to the game's list now. */
const linking = new Set<string>();

/** Puts the favourite at the end of the game's shared list. */
function link(favorite: Favorite) {
  const number = sharedNumber(favorite.server);
  if (linking.has(number)) return;
  linking.add(number);
  void addGameServer(favorite.name, favorite.address)
    .then((done) => {
      if (done === 'changed' || done === 'same') mark(favorite.server, true);
      else if (done === 'full') mark(favorite.server, false);
    })
    .finally(() => {
      linking.delete(number);
    });
}

/**
 * The game's list as the core gave it: a favourite taken out there leaves the
 * favourites; one not linked yet (marked before or while the list was not
 * shared) is linked now.
 */
export function followGameServers(view: { on: boolean; servers: readonly { address: string }[] }) {
  if (!view.on) return;
  const keys = new Set(view.servers.map((one) => gameKey(one.address)));
  for (const favorite of read()) {
    const there = keys.has(gameKey(favorite.address));
    if (favorite.inGame === true && !there && !linking.has(sharedNumber(favorite.server))) {
      drop(favorite.server);
    } else if (favorite.inGame === undefined) {
      if (there) mark(favorite.server, true);
      else link(favorite);
    }
  }
}

onGameServers(followGameServers);

/** Keeps the name and address the server has now, so they are found after it is gone. */
export function updateFavorite(server: SharedServer, name: string, address: string) {
  const kept = read();
  const at = kept.findIndex((one) => same(one.server, server));
  const old = kept[at];
  if (old === undefined) return;
  const fresh = favoriteOf({ number: sharedNumber(server), name, address, added: old.added });
  if (fresh === null || (fresh.name === old.name && fresh.address === old.address)) return;
  write(kept.map((one, index) => (index === at ? fresh : one)));
}

/** An ad that ended is kept by the catalog's number when the catalog has its address. */
export function moveFavorite(from: SharedServer, to: SharedServer) {
  const kept = read();
  if (kept.some((one) => same(one.server, to))) {
    drop(from);
    return;
  }
  write(kept.map((one) => (same(one.server, from) ? { ...one, server: to } : one)));
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  // Another window of the launcher changed them.
  const onStorage = (event: StorageEvent) => {
    if (event.key !== KEY) return;
    memory = null;
    listener();
  };
  window.addEventListener('storage', onStorage);
  return () => {
    listeners.delete(listener);
    window.removeEventListener('storage', onStorage);
  };
}

/** The favourites, newest first; renders again when they change. */
export function useFavorites(): readonly Favorite[] {
  return useSyncExternalStore(subscribe, read, read);
}

/** For tests: none kept. */
export function forgetFavorites() {
  memory = null;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
}
