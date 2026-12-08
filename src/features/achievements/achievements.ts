// The achievements the whole interface shares: how many are new to the
// player (the count on the rail's Accounts and in the profile's strip), the
// achievements screen opened from Accounts, and the ones just earned, shown one
// by one. The core works out what is earned; a check runs at start, after each
// game, when a word the achievements count is noted, and when Accounts opens.
import { useSyncExternalStore } from 'react';
import type { AchievementItem, AchievementsCheck } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { language } from '../../lib/strings';
import { drawsOwn } from './icons';
import { learnSent } from './sent';
import { words } from './words';

interface State {
  /** The last check, for the profile's strip. */
  summary: AchievementsCheck | null;
  /** Earned or taken since the player last looked. */
  unseen: number;
  /** The achievements screen is open in Accounts. */
  page: boolean;
  /** Achievements just earned, the first shown. */
  toasts: AchievementItem[];
}

/** Achievements waiting to be shown, at most: the reward window lists them all, the
 * toast one by one; more at once are seen on the screen. */
const MAX_TOASTS = 40;

let state: State = { summary: null, unseen: 0, page: false, toasts: [] };
const listeners = new Set<() => void>();

function set(change: Partial<State>): void {
  state = { ...state, ...change };
  for (const listener of listeners) listener();
}

export function useAchievements(): State {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => state,
  );
}

let running: Promise<void> | null = null;
let again = false;

/** Asks the core what is earned now; one check at a time, one more when asked meanwhile. */
export function checkAchievements(): Promise<void> {
  if (running !== null) {
    again = true;
    return running;
  }
  running = ipc
    .achievementsCheck(language())
    .then(async (found) => {
      if (found === null) return;
      await learnSent(found.sent, drawsOwn);
      set({
        summary: found,
        unseen: state.page ? 0 : found.unseen,
        // One with no words in the catalogs or the book is seen on the screen alone.
        toasts: [
          ...state.toasts,
          ...found.fresh
            .map(({ id, icon, need, trophy }) => ({
              id,
              icon,
              need,
              trophy,
              earnedAt: 0,
              progress: null,
            }))
            .filter((item) => words(item) !== null),
        ].slice(0, MAX_TOASTS),
      });
    })
    .catch(() => undefined)
    .finally(() => {
      running = null;
      if (again) {
        again = false;
        void checkAchievements();
      }
    });
  return running;
}

/** Opens the achievements screen: what was new is seen from now on. */
export function openAchievements(): void {
  set({ page: true, unseen: 0, toasts: [] });
}

export function closeAchievements(): void {
  set({ page: false });
}

/** The toast shown is closed; the next waits its turn. */
export function dismissToast(): void {
  set({ toasts: state.toasts.slice(1) });
}

/** The reward window is closed: everything it showed was seen. */
export function dismissToasts(): void {
  set({ toasts: [] });
}

/** For tests: back to the start. */
export function resetAchievements(): void {
  state = { summary: null, unseen: 0, page: false, toasts: [] };
  running = null;
  again = false;
  for (const listener of listeners) listener();
}
