// "Smooth play" asked for from outside its card, by the player's button in the uninstaller
// the card turns it on, so its progress and its error show where the switch is.

type Then = () => void;

let asked: { instanceId: string; then: Then } | null = null;
const listeners = new Set<() => void>();

/** Asks the card of this installation to turn "Smooth play" on, then does `then`. */
export function askSmooth(instanceId: string, then: Then) {
  asked = { instanceId, then };
  for (const listener of listeners) listener();
}

/** What was asked of this installation's card, once. */
export function takeSmoothAsk(instanceId: string): Then | null {
  if (asked?.instanceId !== instanceId) return null;
  const { then } = asked;
  asked = null;
  return then;
}

/** The card listens while it is on screen; returns the stop. */
export function onSmoothAsk(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
