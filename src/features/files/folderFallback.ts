import type { FolderFallback } from '../../lib/contracts';

type Listener = (fallback: FolderFallback) => void;

const listeners = new Set<Listener>();

/** Announces an Android folder-open fallback so the global bottom-sheet opens. */
export function showFolderFallback(fallback: FolderFallback): void {
  for (const listener of listeners) {
    listener(fallback);
  }
}

/** Subscribes to Android folder-open fallback events. */
export function onFolderFallback(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
