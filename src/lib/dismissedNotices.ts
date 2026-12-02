import { idStore } from './idStore';

/** Notice keys dismissed permanently by the player, kept in browser storage. */
const KEY_SHAPE = /^[a-zA-Z0-9._:-]{1,80}$/;
const dismissed = idStore('ui.dismissedNotices', KEY_SHAPE, 100);
const listeners = new Set<() => void>();

export function isNoticeDismissed(key: string): boolean {
  return dismissed.has(key);
}

export function dismissNotice(key: string) {
  dismissed.add(key);
  for (const listener of listeners) listener();
}

/** Runs `listener` whenever any notice is dismissed or reset. */
export function onDismissedNoticesChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** For tests: show every dismissible notice again. */
export function forgetDismissedNotices() {
  dismissed.forget();
  for (const listener of listeners) listener();
}
