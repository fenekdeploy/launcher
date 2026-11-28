// The gamepad mode's state: on while the player uses a gamepad in the launcher,
// off at the first mouse move, key or touch. Kept here so the hints row and the
// settings switch read the same; `<html data-pad="on">` lets CSS show the focus big.
import { useSyncExternalStore } from 'react';
import type { PadLayout } from './padInput';

export interface PadModeState {
  on: boolean;
  layout: PadLayout;
}

/** The player's choice in Settings: `off` keeps the mode from turning on by itself. */
export const PAD_MODE_KEY = 'gamepad.mode';

let state: PadModeState = { on: false, layout: 'xbox' };
const listeners = new Set<() => void>();

export function padModeState(): PadModeState {
  return state;
}

export function setPadMode(next: Partial<PadModeState>) {
  const merged = { ...state, ...next };
  if (merged.on === state.on && merged.layout === state.layout) return;
  state = merged;
  if (merged.on) document.documentElement.dataset.pad = 'on';
  else delete document.documentElement.dataset.pad;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The mode as components see it. */
export function usePadMode(): PadModeState {
  return useSyncExternalStore(subscribe, padModeState, padModeState);
}

/** Whether the player turned the mode off in Settings. */
export function padModeAllowed(): boolean {
  try {
    return localStorage.getItem(PAD_MODE_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function allowPadMode(allowed: boolean) {
  try {
    if (allowed) localStorage.removeItem(PAD_MODE_KEY);
    else localStorage.setItem(PAD_MODE_KEY, 'off');
  } catch {
    // A private window: the choice lasts until the window closes.
  }
  if (!allowed) setPadMode({ on: false });
}
