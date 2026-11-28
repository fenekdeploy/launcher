import { useEffect, useLayoutEffect, useRef, useSyncExternalStore } from 'react';
import { ipc } from './ipc';

/** What a screen with changes not saved yet can do with them. */
export interface UnsavedChanges {
  /** Saves them; true once all of them are saved. */
  save: () => Promise<boolean>;
  /** Drops them: the fields show what is saved. */
  discard: () => void;
}

interface Holder {
  changes: () => UnsavedChanges;
}

/** Where the player was going when the question came up. */
type Leave = () => void | Promise<void>;

/** One screen at a time holds changes: the settings section shown. */
let holder: Holder | null = null;
let asking: Leave | null = null;
let answering = false;
const listeners = new Set<() => void>();

function changed() {
  for (const listener of listeners) listener();
}

/** The core is told, so closing the window asks too; a failure only loses that. */
function tell(unsaved: boolean): Promise<void> {
  return ipc.setUnsavedSettings(unsaved).catch(() => undefined);
}

async function release(entry: Holder): Promise<void> {
  if (holder !== entry) return;
  holder = null;
  await tell(false);
}

/**
 * Marks the screen as holding changes not saved while `dirty` is true: leaving it
 * (another section, another screen, closing the window) asks first.
 */
export function useUnsaved(dirty: boolean, changes: UnsavedChanges): void {
  const latest = useRef(changes);
  useLayoutEffect(() => {
    latest.current = changes;
  });
  useEffect(() => {
    if (!dirty) return;
    const entry: Holder = { changes: () => latest.current };
    holder = entry;
    void tell(true);
    return () => {
      void release(entry);
    };
  }, [dirty]);
}

/**
 * Goes where the player asked at once, or after the question about the changes not
 * saved yet: Save, Don't save or Stay.
 */
export function leaveGuarded(go: Leave): void {
  if (holder === null) {
    void go();
    return;
  }
  asking = go;
  changed();
}

function close() {
  asking = null;
  answering = false;
  changed();
}

/** The question's answers, for the one dialog that asks it (`LeaveDialog`). */
export const leaveAnswers = {
  save: async (): Promise<void> => {
    const entry = holder;
    const go = asking;
    if (answering) return;
    if (entry === null || go === null) {
      close();
      return;
    }
    answering = true;
    changed();
    const saved = await entry
      .changes()
      .save()
      .catch(() => false);
    if (!saved) {
      // The bar says what went wrong; the player stays with the changes.
      close();
      return;
    }
    await release(entry);
    close();
    await go();
  },
  discard: async (): Promise<void> => {
    const entry = holder;
    const go = asking;
    if (answering) return;
    if (entry === null || go === null) {
      close();
      return;
    }
    entry.changes().discard();
    await release(entry);
    close();
    await go();
  },
  stay: (): void => {
    if (answering) return;
    close();
  },
};

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Whether the question shows, and whether Save is under way. */
export function useLeaveQuestion(): { open: boolean; answering: boolean } {
  const open = useSyncExternalStore(subscribe, () => asking !== null);
  const busy = useSyncExternalStore(subscribe, () => answering);
  return { open, answering: busy };
}

/** Tests only: forgets every screen and question. */
export function forgetUnsaved(): void {
  holder = null;
  asking = null;
  answering = false;
  changed();
}
