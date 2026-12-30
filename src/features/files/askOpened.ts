// The import dialog was given a world, a mod or a pack instead of an installation: the core
// keeps the file, and the "Open file" sheet asks for it.
const listeners = new Set<() => void>();

/** Tells the sheet that a file waits. */
export function askOpened() {
  for (const listener of listeners) listener();
}

/** Tells when a file waits. */
export function onAskOpened(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
