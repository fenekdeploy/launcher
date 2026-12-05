import { useSyncExternalStore } from 'react';
import type { LauncherError } from '../../lib/contracts';
import { isLauncherError } from '../../lib/ipc';

/** The command that installs Apple's Rosetta 2 from Terminal, named in the dialog's help. */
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

/** Whether a rejected install of Rosetta 2 means the player closed macOS's password window. */
export function isRosettaCancelled(reason: unknown): boolean {
  return (
    isLauncherError(reason) &&
    reason.code === 'OPERATION_CANCELLED' &&
    reason.safeDetails?.['reason'] === 'rosetta_cancelled'
  );
}

/**
 * Failure IDs whose Rosetta 2 dialog the player dismissed (newest last). Kept in this
 * computer's browser storage: the main window is remade after a game it was unloaded
 * for, and an in-memory list made the dialog come back after every game.
 */
const KEY = 'rosetta.dismissed';
/** Kept at most: one per failed operation or run. */
const KEPT = 32;
/** IDs are the core's UUIDs; anything longer is not one. */
const MAX_ID = 64;
const dismissed: string[] = readDismissed();

function readDismissed(): string[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    if (!Array.isArray(raw)) return [];
    return raw
      .filter((id): id is string => typeof id === 'string' && id.length > 0 && id.length <= MAX_ID)
      .slice(-KEPT);
  } catch {
    return [];
  }
}

function keepDismissed() {
  try {
    localStorage.setItem(KEY, JSON.stringify(dismissed));
  } catch {
    // Kept for this window only.
  }
}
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
    keepDismissed();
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
    if (at !== -1) {
      dismissed.splice(at, 1);
      keepDismissed();
    }
  }
  manualOpen = true;
  changed();
}

/** Clears store state between unit tests. */
export function resetRosettaStore() {
  dismissed.length = 0;
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing kept.
  }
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
