// The invite the player came with (`fenek://invite/<code>`): kept until they are
// signed in and answered, since a new player makes an account and confirms its email
// first, maybe on another day.
import { useSyncExternalStore } from 'react';

const KEY = 'friends.cameBy';
const KEPT_MS = 7 * 24 * 60 * 60 * 1000;
const CODE = /^[2-9a-hjkmnp-z]{8}$/;

export interface CameBy {
  code: string;
  /** When it came: the same link pressed again is asked again. */
  at: number;
}

const listeners = new Set<() => void>();
let now: CameBy | null | undefined;

function read(): CameBy | null {
  try {
    const kept: unknown = JSON.parse(window.localStorage.getItem(KEY) ?? 'null');
    if (kept === null || typeof kept !== 'object') return null;
    const { code, at } = kept as Record<string, unknown>;
    if (typeof code !== 'string' || !CODE.test(code) || typeof at !== 'number') return null;
    const age = Date.now() - at;
    return age >= 0 && age < KEPT_MS ? { code, at } : null;
  } catch {
    return null;
  }
}

function set(next: CameBy | null) {
  now = next;
  try {
    if (next === null) window.localStorage.removeItem(KEY);
    else window.localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // A full storage keeps it for this run only.
  }
  for (const listener of listeners) listener();
}

/** The player opened a friend's invite. */
export function cameByInvite(code: string) {
  if (CODE.test(code)) set({ code, at: Date.now() });
}

/** It was answered. */
export function inviteAnswered() {
  set(null);
}

/** Reads the kept invite afresh (tests start so). */
export function forgetCameBy() {
  now = undefined;
}

export function useCameBy(): CameBy | null {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    () => (now === undefined ? (now = read()) : now),
  );
}
