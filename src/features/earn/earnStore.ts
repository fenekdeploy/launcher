// The creator program's view, shared by the rail's card and the Earn
// screen: asked once the launcher has started, again when the launcher account
// changes and whenever the screen opens or the player asks.
import { useEffect, useSyncExternalStore } from 'react';
import type { EarnView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

export interface EarnState {
  /** null until the first answer. */
  view: EarnView | null;
  /** Asking the service now. */
  loading: boolean;
}

let state: EarnState = { view: null, loading: false };
let asked: string | null | undefined;
let ticket = 0;
const listeners = new Set<() => void>();

function set(next: EarnState) {
  state = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Asks the core; the newest ask wins when several overlap. */
export async function loadEarn(refresh: boolean): Promise<void> {
  const mine = ++ticket;
  set({ ...state, loading: true });
  try {
    const view = await ipc.earnView(refresh);
    // An older core (or a test without the command) answers nothing.
    if (mine === ticket) set({ view: typeof view === 'object' ? view : null, loading: false });
  } catch {
    if (mine === ticket) set({ ...state, loading: false });
  }
}

/** Puts an answer the core gave elsewhere (joining) in place. */
export function putEarn(view: EarnView): void {
  ticket++;
  set({ view, loading: false });
}

/** Whether Earn shows in the rail: the program is open, or the player tests it. */
export function earnShown(view: EarnView | null): boolean {
  return (
    view !== null &&
    (view.rules?.open === true || view.cabinet?.visible === true || view.outdated?.shown === true)
  );
}

/** The program's view; asked again when `account` (the launcher account's ID) changes. */
export function useEarn(account: string | null): EarnState {
  useEffect(() => {
    if (asked === account) return;
    asked = account;
    void loadEarn(false);
  }, [account]);
  return useSyncExternalStore(subscribe, () => state);
}

/** For tests: forget everything. */
export function resetEarn(): void {
  state = { view: null, loading: false };
  asked = undefined;
  ticket = 0;
}
