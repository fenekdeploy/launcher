import { useSyncExternalStore } from 'react';
import type { LauncherError } from '../../lib/contracts';

/** Command players run in macOS Terminal to install Apple's Rosetta 2. */
export const ROSETTA_COMMAND = 'softwareupdate --install-rosetta';

/** Whether `error` reports that Rosetta 2 is missing on Apple silicon. */
export function isRosettaRequired(error: LauncherError | null | undefined): boolean {
  return (
    error !== null &&
    error !== undefined &&
    error.code === 'UNSUPPORTED_PLATFORM' &&
    error.safeDetails?.['reason'] === 'rosetta_required'
  );
}

/** Failure IDs whose Rosetta 2 dialog the player dismissed (newest last). */
const dismissed: string[] = [];
/** Kept at most: one per failed operation or run. */
const KEPT = 32;
/** Manual open request from an inline error notice (e.g. a world server start). */
let manualOpen = false;
const listeners = new Set<() => void>();

function changed() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Dismisses the automatic Rosetta 2 dialog for this failed operation or run. */
export function dismissRosetta(eventId: string) {
  manualOpen = false;
  if (!dismissed.includes(eventId)) {
    dismissed.push(eventId);
    if (dismissed.length > KEPT) dismissed.shift();
  }
  changed();
}

/** Closes a manually opened Rosetta 2 dialog. */
export function closeManualRosetta() {
  if (!manualOpen) return;
  manualOpen = false;
  changed();
}

/** Reopens the Rosetta 2 dialog for a previously dismissed failure, or standalone. */
export function openRosettaGuide(eventId?: string) {
  if (eventId !== undefined) {
    const at = dismissed.indexOf(eventId);
    if (at !== -1) dismissed.splice(at, 1);
  }
  manualOpen = true;
  changed();
}

/** Clears store state between unit tests. */
export function resetRosettaStore() {
  dismissed.length = 0;
  manualOpen = false;
  changed();
}

/** Whether the Rosetta 2 dialog was dismissed for `eventId`. */
export function useRosettaDismissed(eventId: string | null): boolean {
  return useSyncExternalStore(subscribe, () => eventId !== null && dismissed.includes(eventId));
}

/** Whether the player explicitly clicked "How to install Rosetta 2". */
export function useRosettaManualOpen(): boolean {
  return useSyncExternalStore(subscribe, () => manualOpen);
}
