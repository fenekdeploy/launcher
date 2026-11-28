// Which account the nick window is open for, shared by the window and the
// players table.

/** The account the nick window is open for: null for the one just signed in without a
 * nick, a profile id (and its head) for a nick change; undefined while it is closed. */
type Open = { id: string; head: string | null } | null | undefined;

let open: Open = undefined;
const listeners = new Set<() => void>();

export function setNickShown(next: Open) {
  open = next;
  for (const listener of listeners) listener();
}

/** Opens the nick window: for the account just signed in (null), or to change a
 * saved account's nick. */
export function openNick(profileId: string | null, head: string | null = null): void {
  setNickShown(profileId === null ? null : { id: profileId, head });
}

export function subscribeNick(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The account the window is open for now. */
export function nickShown(): Open {
  return open;
}
