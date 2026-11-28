import { useSyncExternalStore } from 'react';

/**
 * What the favourites show over the catalog: the save dialog of a project and
 * the line that says where a press saved it. Any bookmark asks for them here; the
 * catalog screen shows them once.
 */

export interface Saving {
  project: string;
  title: string;
}

export interface Toast {
  /** Grows with each toast, so the same words read again. */
  key: number;
  text: string;
  /** "Change" opens the save dialog of this project. */
  change: Saving | null;
}

interface Shown {
  saving: Saving | null;
  toast: Toast | null;
}

let shown: Shown = { saving: null, toast: null };
let next = 0;
const listeners = new Set<() => void>();

function set(change: Partial<Shown>) {
  shown = { ...shown, ...change };
  for (const listener of listeners) listener();
}

export function openSave(saving: Saving) {
  set({ saving });
}

export function closeSave() {
  set({ saving: null });
}

export function showToast(text: string, change: Saving | null = null) {
  next += 1;
  set({ toast: { key: next, text, change } });
}

export function hideToast() {
  set({ toast: null });
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useFavsUi(): Shown {
  return useSyncExternalStore(
    subscribe,
    () => shown,
    () => shown,
  );
}

/** Forgets what is shown (tests). */
export function forgetFavsUi() {
  shown = { saving: null, toast: null };
}
