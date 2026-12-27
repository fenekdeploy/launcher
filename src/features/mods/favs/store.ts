import { useSyncExternalStore } from 'react';
import type { FavFolder, FavOp, FavsView } from '../../../lib/contracts';
import { ipc, onModsFavs } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';

/**
 * The player's favourites in the catalog, shared by every screen that shows a
 * bookmark: the core keeps them (and the account, when signed in); this keeps the last
 * answer and hears when a sync behind a change brings another.
 */

const EMPTY: FavsView = {
  folders: [],
  notes: {},
  codes: [],
  follows: [],
  waits: [],
  signedIn: false,
  waiting: 0,
};
/** The folder the last press saved into: the next press saves there too. */
const LAST_KEY = 'launcher.favs.last';

let view: FavsView = EMPTY;
let loaded = false;
let loading: Promise<void> | null = null;
let unlisten: (() => void) | null = null;
const listeners = new Set<() => void>();

function sound(found: unknown): FavsView | null {
  if (typeof found !== 'object' || found === null) return null;
  const f = found as Partial<FavsView>;
  if (!Array.isArray(f.folders) || typeof f.notes !== 'object' || (f.notes as unknown) === null)
    return null;
  return {
    folders: f.folders,
    notes: f.notes,
    codes: Array.isArray(f.codes) ? f.codes : [],
    follows: Array.isArray(f.follows) ? f.follows : [],
    waits: Array.isArray(f.waits) ? f.waits : [],
    signedIn: f.signedIn === true,
    waiting: typeof f.waiting === 'number' ? f.waiting : 0,
  };
}

function set(next: FavsView) {
  view = next;
  loaded = true;
  for (const listener of listeners) listener();
}

/** Takes an answer of the core that holds the folders (a share, a code taken back). */
export function takeFavs(found: unknown) {
  take(found);
}

function take(found: unknown) {
  const next = sound(found);
  if (next !== null) set(next);
}

let loadingSync = false;
let lastSyncedAt = 0;
const SYNC_FRESH_MS = 60_000;

/** Reads the favourites; with `sync`, brought together with the account first. */
export function loadFavs(sync = false): Promise<void> {
  if (unlisten === null) {
    unlisten = onModsFavs(take);
  }
  if (loading !== null && (!sync || loadingSync)) return loading;
  if (sync && loaded && Date.now() - lastSyncedAt < SYNC_FRESH_MS) return Promise.resolve();
  loadingSync = sync;
  const pending = ipc
    .modsFavs(sync)
    .then((found) => {
      take(found);
      if (sync) lastSyncedAt = Date.now();
    })
    .catch(() => {
      // No data folder yet, or the core is not there (tests): nothing saved.
    })
    .finally(() => {
      if (loading === pending) {
        loading = null;
        loadingSync = false;
      }
    });
  loading = pending;
  return pending;
}

/** Applies changes; the answer is the folders after them. */
export async function changeFavs(ops: FavOp[]): Promise<FavsView> {
  const found = await ipc.modsFavsChange(ops);
  take(found);
  return view;
}

/** The favourites once read: waits for a read still going (the first sync after sign-in). */
export async function currentFavs(): Promise<FavsView> {
  if (loading !== null) await loading;
  else if (!loaded) await loadFavs();
  return view;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  if (!loaded && loading === null) void loadFavs(true);
  return () => {
    listeners.delete(listener);
  };
}

function snapshot(): FavsView {
  return view;
}

/** The favourites, kept up to date. */
export function useFavs(): FavsView {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

/** Forgets what was read (tests). */
export function forgetFavs() {
  view = EMPTY;
  loaded = false;
  loading = null;
  loadingSync = false;
  lastSyncedAt = 0;
  unlisten?.();
  unlisten = null;
}

/** A new id for a folder. */
export function newFolderId(): string {
  return crypto.randomUUID();
}

/** The folders that keep the project. */
export function foldersOf(favs: FavsView, project: string): FavFolder[] {
  return favs.folders.filter((f) => f.projects.includes(project));
}

/** How many projects are saved, each once. */
export function savedCount(favs: FavsView): number {
  return new Set(favs.folders.flatMap((f) => f.projects)).size;
}

function lastFolder(): string | null {
  try {
    return localStorage.getItem(LAST_KEY);
  } catch {
    return null;
  }
}

/** Remembers the folder saved into last. */
export function rememberFolder(id: string) {
  try {
    localStorage.setItem(LAST_KEY, id);
  } catch {
    // Not kept: the first folder is the next one.
  }
}

/**
 * What a press of the bookmark on an unsaved project does: saves it into the folder
 * saved into last, the first folder, or a new "Favourites" folder when there is none.
 */
export function quickSaveOps(
  favs: FavsView,
  project: string,
): { ops: FavOp[]; folder: string; folderId: string } {
  const last = lastFolder();
  const into =
    favs.folders.find((f) => f.id === last && f.projects.length < 500) ??
    favs.folders.find((f) => f.projects.length < 500);
  if (into !== undefined) {
    return { ops: [{ op: 'add', folder: into.id, project }], folder: into.name, folderId: into.id };
  }
  const id = newFolderId();
  const name = strings.mods.favs.defaultFolder;
  return {
    ops: [
      { op: 'folder', id, name, about: '' },
      { op: 'add', folder: id, project },
    ],
    folder: name,
    folderId: id,
  };
}
