import { describeIpcError, isLauncherError } from '../../lib/ipc';
import { pointChanged } from './restorePoint';

/** The safe detail the core puts on an error of its copy step. */
const COPY_STEP = 'worldCopy';

/** Whether a command failed at copying the worlds before a change. */
export function isCopyFailure(error: unknown): boolean {
  return isLauncherError(error) && error.safeDetails?.step === COPY_STEP;
}

export interface Asking {
  reason: string;
  answer: (goOn: boolean) => void;
}

let asking: Asking | null = null;
const listeners = new Set<() => void>();

/** The question asked now, if any. */
export function askingNow(): Asking | null {
  return asking;
}

/** Hears when the question comes or goes. */
export function onAsking(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function set(next: Asking | null) {
  asking = next;
  for (const listener of listeners) listener();
}

/** Asks the player whether to go on without the copy; false when there is no dialog. */
function ask(reason: string): Promise<boolean> {
  if (listeners.size === 0) return Promise.resolve(false);
  return new Promise((resolve) => {
    asking?.answer(false);
    set({
      reason,
      answer: (goOn) => {
        set(null);
        resolve(goOn);
      },
    });
  });
}

/**
 * Runs a change of an installation's mods: the core copies the worlds first;
 * when that fails, the player chooses "Update without a copy" (the change runs again
 * without it) or "Cancel" (the copy's error is the answer).
 */
export async function withCopy<T>(
  instanceId: string,
  run: (withoutCopy: boolean) => Promise<T>,
): Promise<T> {
  try {
    const result = await run(false);
    pointChanged(instanceId);
    return result;
  } catch (error: unknown) {
    if (!isCopyFailure(error) || !(await ask(describeIpcError(error)))) throw error;
    const result = await run(true);
    pointChanged(instanceId);
    return result;
  }
}
