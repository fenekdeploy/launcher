import { useEffect, useState } from 'react';
import type { FavOp, FavShared } from '../../../lib/contracts';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { changeFavs, newFolderId } from './store';

/**
 * Friends' folders (stage 3): read live by their codes, never changed here.
 * What a code showed is kept for the session, so going back to a folder does not ask
 * again; its name is kept on this computer, so the folder list has it before the
 * folder is read.
 */

const NAMES_KEY = 'launcher.favs.friendNames';
/** Names kept at most (the catalog lets an account follow 50). */
const MAX_NAMES = 100;
/** Ops sent in one change. */
const OPS_PER_CHANGE = 100;

const read = new Map<string, FavShared>();

function names(): Record<string, string> {
  try {
    const found: unknown = JSON.parse(window.localStorage.getItem(NAMES_KEY) ?? '{}');
    if (typeof found !== 'object' || found === null || Array.isArray(found)) return {};
    return Object.fromEntries(
      Object.entries(found as Record<string, unknown>).filter(
        (entry): entry is [string, string] => typeof entry[1] === 'string',
      ),
    );
  } catch {
    return {};
  }
}

/** The name a friend's folder had when it was last read, or null. */
export function friendName(code: string): string | null {
  return names()[code] ?? null;
}

function rememberName(shared: FavShared) {
  try {
    const entries = [
      ...Object.entries(names()).filter(([code]) => code !== shared.code),
      [shared.code, shared.name] as const,
    ].slice(-MAX_NAMES);
    window.localStorage.setItem(NAMES_KEY, JSON.stringify(Object.fromEntries(entries)));
  } catch {
    // No storage: the list shows the code instead.
  }
}

/** Reads a folder by its code (again, with `fresh`). */
export async function readShared(code: string, fresh = false): Promise<FavShared> {
  const kept = read.get(code);
  if (kept !== undefined && !fresh) return kept;
  const shared = await ipc.modsFavShared(code);
  read.set(code, shared);
  rememberName(shared);
  return shared;
}

/** Forgets what was read (tests). */
export function forgetShared() {
  read.clear();
}

export type SharedRead =
  | { state: 'none' }
  | { state: 'loading' }
  | { state: 'failed'; error: string }
  | { state: 'ready'; folder: FavShared };

/** The friend's folder of `code` (none for null), read once per session. */
export function useShared(code: string | null, tries: number): SharedRead {
  const [got, setGot] = useState<{ key: string; read: SharedRead } | null>(null);
  const key = `${code ?? ''} ${String(tries)}`;
  useEffect(() => {
    if (code === null) return;
    let live = true;
    readShared(code, tries > 0)
      .then((folder) => {
        if (live) setGot({ key, read: { state: 'ready', folder } });
      })
      .catch((e: unknown) => {
        if (live) setGot({ key, read: { state: 'failed', error: describeIpcError(e) } });
      });
    return () => {
      live = false;
    };
  }, [code, key, tries]);
  if (code === null) return { state: 'none' };
  return got?.key === key ? got.read : { state: 'loading' };
}

/** The changes that make a friend's folder the player's own: a new folder with its
 * projects (their notes stay the friend's). */
export function copyOps(shared: FavShared): { id: string; parts: FavOp[][] } {
  const id = newFolderId();
  const ops: FavOp[] = [
    { op: 'folder', id, name: shared.name, about: shared.about },
    ...shared.projects.map((project) => ({ op: 'add' as const, folder: id, project })),
  ];
  const parts: FavOp[][] = [];
  for (let at = 0; at < ops.length; at += OPS_PER_CHANGE) {
    parts.push(ops.slice(at, at + OPS_PER_CHANGE));
  }
  return { id, parts };
}

/** Saves a friend's folder as the player's own; answers the new folder's id. */
export async function saveCopy(shared: FavShared): Promise<string> {
  const { id, parts } = copyOps(shared);
  for (const part of parts) await changeFavs(part);
  return id;
}
