import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import type {
  AppSnapshot,
  GameServer,
  GameServerStatus,
  GameServersPayload,
  GameServersView,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { parseServerAddress } from '../../lib/serverAddress';

/**
 * The game's shared server list for "Favourites" (variant C): the
 * servers of the game's "Multiplayer", in its order. The core keeps the list and
 * checks every change; here it is only read, shown and changed one server at a
 * time. Nothing of it is logged, counted or sent anywhere.
 */
export interface GameList {
  state: 'loading' | 'ready' | 'failed';
  /** Settings → Game shares the list. */
  on: boolean;
  servers: readonly GameServer[];
}

/** The most characters of a name, as the game's own "Add a server" screen. */
export const NAME_MAX = 64;
/** Which installation Play last joined a game server from, by its address. */
const PLAYED_KEY = 'servers.gameInstallation';
const PLAYED_MAX = 500;

/**
 * The address as the list compares it: its host in lower case with the port, and its
 * code and parameters as written; else as the core compares it, trimmed in lower case.
 */
export function gameKey(address: string): string {
  return (parseServerAddress(address)?.full ?? address.trim()).toLowerCase();
}

/**
 * A name as shown: the game's colour and style codes (`§` and the character after
 * it), control and direction marks dropped, cut to a sane length.
 */
export function gameName(name: string): string {
  return (
    name
      .replace(/§./gu, '')
      // eslint-disable-next-line no-control-regex
      .replace(/[\u0000-\u001f\u007f-\u009f‎‏‪-‮⁦-⁩§]/g, '')
      .trim()
      .slice(0, NAME_MAX)
  );
}

/** A picture the core checked, as the `<img>` takes it. */
export function gameIcon(server: GameServer): string | null {
  const icon = server.icon;
  if (icon === undefined || icon.length > 64 * 1024 || !/^[A-Za-z0-9+/]+=*$/.test(icon))
    return null;
  return `data:image/png;base64,${icon}`;
}

let list: GameList = { state: 'loading', on: false, servers: [] };
let started = false;
/** Changes since the launcher started: a read begun before a change is not taken. */
let changes = 0;
const listeners = new Set<() => void>();
const appliers = new Set<(view: GameServersView) => void>();

function set(next: GameList) {
  list = next;
  for (const listener of listeners) listener();
}

/** The core's answer, with only what is well formed of it; null for none. */
function sound(view: unknown): GameServersView | null {
  if (typeof view !== 'object' || view === null) return null;
  const { on, servers, full } = view as Record<string, unknown>;
  if (typeof on !== 'boolean' || !Array.isArray(servers)) return null;
  const kept: GameServer[] = [];
  for (const one of servers.slice(0, 500) as unknown[]) {
    if (typeof one !== 'object' || one === null) continue;
    const { name, address, icon } = one as Record<string, unknown>;
    if (typeof name !== 'string' || typeof address !== 'string' || address.length > 512) continue;
    kept.push(typeof icon === 'string' ? { name, address, icon } : { name, address });
  }
  return { on, servers: kept, full: full === true };
}

function take(answer: unknown): GameServersView | null {
  const view = sound(answer);
  if (view === null) {
    if (list.state !== 'ready') set({ ...list, state: 'failed' });
    return null;
  }
  set({ state: 'ready', on: view.on, servers: view.servers });
  for (const apply of appliers) apply(view);
  return view;
}

/** Reads the list again: after a game, or a change of Settings → Game. */
export function reloadGameServers() {
  started = true;
  const at = changes;
  void ipc.gameServers().then(
    (view) => {
      if (at === changes) take(view);
    },
    () => {
      if (at === changes && list.state !== 'ready') set({ ...list, state: 'failed' });
    },
  );
}

/** What a change did; `off` when the list is not shared, `failed` when it was not made. */
export type GameEdit = 'changed' | 'same' | 'full' | 'off' | 'failed';

function sameList(a: readonly GameServer[], b: readonly GameServer[]): boolean {
  return (
    a.length === b.length &&
    a.every((one, index) => one.address === b[index]?.address && one.name === b[index].name)
  );
}

async function edit(change: GameServersPayload, early?: readonly GameServer[]): Promise<GameEdit> {
  changes += 1;
  const at = changes;
  const before = list.servers;
  // A move shows at once; the core's answer then stands.
  if (early !== undefined) set({ ...list, servers: early });
  try {
    const view = sound(await ipc.editGameServers(change));
    if (view === null) {
      if (at === changes && early !== undefined) set({ ...list, servers: before });
      return 'failed';
    }
    if (at === changes) take(view);
    if (view.full) return 'full';
    return sameList(view.servers, before) ? 'same' : 'changed';
  } catch {
    if (at === changes && early !== undefined) set({ ...list, servers: before });
    // The core refuses a change while the list is not shared.
    if (!list.on) return 'off';
    return 'failed';
  }
}

/** Adds a server at the end of the game's list. */
export function addGameServer(name: string, address: string): Promise<GameEdit> {
  return edit({ add: { name, address } });
}

/** Takes the server at this address out of the game's list. */
export function removeGameServer(address: string): Promise<GameEdit> {
  return edit({ remove: address });
}

/** Gives the server at this address a new name; an empty one is the game's own. */
export function renameGameServer(address: string, name: string): Promise<GameEdit> {
  return edit({ rename: { address, name: name.slice(0, NAME_MAX * 2) } });
}

/** Places the server at this address `to`-th in the game's list, counted from 0. */
export function moveGameServer(address: string, to: number): Promise<GameEdit> {
  const key = gameKey(address);
  const from = list.servers.findIndex((one) => gameKey(one.address) === key);
  if (from < 0 || !Number.isInteger(to) || to < 0) return Promise.resolve('same');
  const place = Math.min(to, list.servers.length - 1);
  if (place === from) return Promise.resolve('same');
  const early = [...list.servers];
  const [moved] = early.splice(from, 1);
  if (moved !== undefined) early.splice(place, 0, moved);
  return edit({ move: { address, to: place } }, early);
}

/** The game's server at this address, if the list has one. */
export function gameServerAt(address: string): GameServer | undefined {
  const key = gameKey(address);
  return list.servers.find((one) => gameKey(one.address) === key);
}

/** Hears every list the core gives, to keep the bookmarks in step (`favorites.ts`). */
export function onGameServers(apply: (view: GameServersView) => void): () => void {
  appliers.add(apply);
  return () => {
    appliers.delete(apply);
  };
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!started) reloadGameServers();
  return () => {
    listeners.delete(listener);
  };
}

function current() {
  return list;
}

/**
 * The game's list; read again when a game ends (the core takes in what the player
 * changed there before it says the game ended) and when Settings → Game changes.
 */
export function useGameServers(snapshot: AppSnapshot): GameList {
  const running = snapshot.currentRun !== null;
  const choice = snapshot.settings.gameSettings;
  const shared = choice.on && choice.servers;
  useEffect(() => {
    if (!running && started) reloadGameServers();
  }, [running, shared]);
  return useSyncExternalStore(subscribe, current, current);
}

/** Statuses asked at once; the core keeps to the same. */
const STATUS_AT_ONCE = 4;
/** How often a shown server is asked again; the core answers from memory in between. */
export const STATUS_EVERY_MS = 60_000;
const VERSION_MAX = 64;
const MOTD_MAX = 256;

/** The core's answer, with only what is well formed of it. */
function statusOf(raw: unknown): GameServerStatus {
  if (typeof raw !== 'object' || raw === null) return { state: 'unknown' };
  const { state, version, online, max, pingMs, motd } = raw as Record<string, unknown>;
  if (state === 'down') return { state: 'down' };
  if (state !== 'up') return { state: 'unknown' };
  const whole = (n: unknown) =>
    typeof n === 'number' && Number.isInteger(n) && n >= 0 && n <= 10_000_000 ? n : undefined;
  const text = (t: unknown, most: number) =>
    typeof t === 'string' && t !== '' ? gameName(t).slice(0, most) || undefined : undefined;
  const up: GameServerStatus = { state: 'up' };
  const v = text(version, VERSION_MAX);
  const o = whole(online);
  const m = whole(max);
  const p = whole(pingMs);
  const d = typeof motd === 'string' ? motd.trim().slice(0, MOTD_MAX) || undefined : undefined;
  if (v !== undefined) up.version = v;
  if (o !== undefined) up.online = o;
  if (m !== undefined) up.max = m;
  if (p !== undefined) up.pingMs = p;
  if (d !== undefined) up.motd = d;
  return up;
}

/**
 * The live status of the shown game servers (stage 3), asked from this
 * computer while they are shown: a few at a time, each again once a minute.
 */
export function useGameStatuses(
  addresses: readonly string[],
  /** An installation's own list (stage 5) instead of the shared one. */
  instanceId?: string,
): ReadonlyMap<string, GameServerStatus> {
  const [statuses, setStatuses] = useState<ReadonlyMap<string, GameServerStatus>>(() => new Map());
  const asked = useRef(new Map<string, number>());
  const queue = useRef<string[]>([]);
  const active = useRef(0);
  const live = useRef(true);
  const wanted = addresses.join('\n');
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
    };
  }, []);
  useEffect(() => {
    const list = wanted === '' ? [] : wanted.split('\n');
    const marks = asked.current;
    const pump = () => {
      while (active.current < STATUS_AT_ONCE) {
        const address = queue.current.shift();
        if (address === undefined) return;
        active.current += 1;
        void ipc
          .gameServerStatus(address, instanceId)
          .then(statusOf, (): GameServerStatus => ({ state: 'unknown' }))
          .then((status) => {
            active.current -= 1;
            if (!live.current) return;
            setStatuses((was) => new Map(was).set(gameKey(address), status));
            pump();
          });
      }
    };
    const ask = () => {
      if (document.hidden) return;
      const now = Date.now();
      for (const address of list) {
        const key = gameKey(address);
        const at = marks.get(key);
        if (at !== undefined && now - at < STATUS_EVERY_MS) continue;
        if (queue.current.includes(address)) continue;
        marks.set(key, now);
        queue.current.push(address);
      }
      pump();
    };
    ask();
    const timer = window.setInterval(ask, STATUS_EVERY_MS);
    const onVisibility = () => {
      if (!document.hidden) ask();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
      // Not asked after all: asked again when shown again.
      for (const address of queue.current) marks.delete(gameKey(address));
      queue.current = [];
    };
  }, [wanted, instanceId]);
  return statuses;
}

function readPlayed(): Record<string, string> {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(PLAYED_KEY) ?? '{}');
    if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return {};
    const kept: Record<string, string> = {};
    for (const [key, id] of Object.entries(raw).slice(0, PLAYED_MAX)) {
      if (typeof id === 'string' && /^[0-9a-f-]{36}$/.test(id) && key.length <= 512) kept[key] = id;
    }
    return kept;
  } catch {
    return {};
  }
}

/** The installation Play last joined this server from, kept on this computer only. */
export function playedFrom(address: string): string | null {
  return readPlayed()[gameKey(address)] ?? null;
}

/** Remembers the installation; servers no longer in the list and gone installations go. */
export function rememberPlayed(address: string, instanceId: string, instances: readonly string[]) {
  const played = readPlayed();
  const keys = new Set(list.servers.map((one) => gameKey(one.address)));
  const kept: Record<string, string> = {};
  for (const [key, id] of Object.entries(played)) {
    if (keys.has(key) && instances.includes(id)) kept[key] = id;
  }
  kept[gameKey(address)] = instanceId;
  try {
    localStorage.setItem(PLAYED_KEY, JSON.stringify(kept));
  } catch {
    // Not kept: the most recent installation is offered next time.
  }
}

/** For tests: nothing read yet. */
export function forgetGameServers() {
  list = { state: 'loading', on: false, servers: [] };
  started = false;
  changes = 0;
  try {
    localStorage.removeItem(PLAYED_KEY);
  } catch {
    // Nothing kept.
  }
}
