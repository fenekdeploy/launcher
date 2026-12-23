// The window of the last crash opened again from another place, such as Fenek's card.

const listeners = new Set<(install: boolean) => void>();

/** Opens the window of the last crash again, when there is one; `install` opens it on the
 * mod the game needs. */
export function openCrashSheet(install = false) {
  for (const listener of listeners) listener(install);
}

/** The main window listens; returns the stop. */
export function onOpenCrashSheet(listener: (install: boolean) => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
