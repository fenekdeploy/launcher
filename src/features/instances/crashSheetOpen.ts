// The window of the last crash opened again from another place, such as Fenek's card.

const listeners = new Set<() => void>();

/** Opens the window of the last crash again, when there is one. */
export function openCrashSheet() {
  for (const listener of listeners) listener();
}

/** The main window listens; returns the stop. */
export function onOpenCrashSheet(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
