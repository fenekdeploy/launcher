// The update's dialog (or a phone's sheet) asked for from another screen, such as the
// crash window when the crash is fixed in the offered version.

const listeners = new Set<() => void>();

/** Opens the update's dialog where an update is offered. */
export function openUpdate() {
  for (const listener of listeners) listener();
}

/** The update badge listens, and the crash window gives way; returns the stop. */
export function onOpenUpdateAsked(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
