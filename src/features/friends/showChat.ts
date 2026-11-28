// A chat shown in the friends sheet from another screen, such as a friend's card in Worlds.

type Listener = (room: string) => void;

const listeners = new Set<Listener>();

/** Opens the friends sheet on the chat `room`. */
export function showChat(room: string) {
  for (const listener of listeners) listener(room);
}

/** The friends sheet listens while it is on screen; returns the stop. */
export function onShowChat(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

const sheetListeners = new Set<() => void>();

/** Opens the friends sheet where it was, such as from the Accounts screen. */
export function showFriends() {
  for (const listener of sheetListeners) listener();
}

/** The friends sheet listens while it is on screen; returns the stop. */
export function onShowFriends(listener: () => void): () => void {
  sheetListeners.add(listener);
  return () => {
    sheetListeners.delete(listener);
  };
}

const hideListeners = new Set<() => void>();

/** Puts the friends sheet away, such as when the phone's game screen asks for Worlds: on
 * a phone the sheet covers the screen asked for. */
export function hideFriends() {
  for (const listener of hideListeners) listener();
}

/** The friends sheet listens while it is on screen; returns the stop. */
export function onHideFriends(listener: () => void): () => void {
  hideListeners.add(listener);
  return () => {
    hideListeners.delete(listener);
  };
}
