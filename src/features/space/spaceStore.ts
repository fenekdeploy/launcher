// "Not enough space": which window is open, and the install that waits for room.
// One store, so the install's notice, the launch bar and any other DISK_FULL error open
// the same window, and the install goes on by itself once there is room.
import { useSyncExternalStore } from 'react';
import type {
  AppSnapshot,
  InstallSize,
  InstanceSummary,
  LauncherError,
  UpdateSpace,
} from '../../lib/contracts';

export interface SpaceAsk {
  /** The bytes the work needs (with the launcher's reserve), when the error said. */
  need: number | null;
  /** Free bytes when it failed, when the error said. */
  free: number | null;
  /** The installation whose install goes on once there is room. */
  instanceId: string | null;
  /** Its name, for the window's first line. */
  name: string | null;
  /** Other work the disk stopped (a mod, a world, a pack): done again once there is room. */
  retry?: () => Promise<unknown>;
  /** The launcher's own update, on the disk that is short of room for it. */
  update?: UpdateSpace;
}

/** How long an install waits for room after the window opened. */
export const WAIT_MS = 30 * 60 * 1000;

interface State {
  open: SpaceAsk | null;
  /** The install that goes on by itself, and until when it waits. */
  waiting: (SpaceAsk & { until: number }) | null;
  /** Counts closings of the window: sizes read before it are read again. */
  epoch: number;
}

let state: State = { open: null, waiting: null, epoch: 0 };
const listeners = new Set<() => void>();

function set(next: State) {
  state = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The window's state, for React. */
export function useSpace(): State {
  return useSyncExternalStore(subscribe, () => state);
}

/** Opens the window; an install named in it, whose need is known, waits for room from now on. */
export function openSpace(ask: SpaceAsk) {
  set({
    ...state,
    open: ask,
    waiting:
      (ask.instanceId === null && ask.retry === undefined && ask.update === undefined) ||
      ask.need === null
        ? state.waiting
        : { ...ask, until: Date.now() + WAIT_MS },
  });
}

export function closeSpace() {
  set({ ...state, open: null, epoch: state.epoch + 1 });
}

/** The install no longer waits: it went on, or the player started something else. */
export function stopWaiting() {
  set({ ...state, waiting: null });
}

/** A whole number of bytes from an error's details, or null. */
function bytesIn(error: LauncherError | null | undefined, key: string): number | null {
  const value = error?.safeDetails?.[key];
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

/** Whether `error` says the disk is full. */
export function isDiskFull(error: LauncherError | null | undefined): boolean {
  return error?.code === 'DISK_FULL';
}

/** What an error says about space: the bytes needed and free, when it says. */
export function spaceOf(error: LauncherError | null | undefined): {
  need: number | null;
  free: number | null;
} {
  return { need: bytesIn(error, 'requiredBytes'), free: bytesIn(error, 'availableBytes') };
}

/**
 * Opens the window for an installation whose last install found the disk full, or whose
 * size before an install does not fit (`size`): that one is not started by itself.
 */
export function openSpaceFor(
  instance: InstanceSummary,
  snapshot: AppSnapshot,
  size: InstallSize | null = null,
) {
  const last = snapshot.recentOperations.find((r) => r.instanceId === instance.id) ?? null;
  const failed = last?.kind === 'install' && last.outcome === 'failed' && isDiskFull(last.error);
  // An install the disk stopped without numbers (a write that ran out of room) waits on
  // the size counted before it, so it still goes on by itself.
  const said = failed ? spaceOf(last.error) : { need: null, free: null };
  const need = said.need ?? size?.need ?? null;
  const free = said.free ?? size?.free ?? null;
  openSpace({ need, free, instanceId: failed ? instance.id : null, name: instance.displayName });
}

/**
 * Commands whose full disk the window does not open for: their own screens offer it, or
 * they write where the player chose (a USB stick, another disk), which clearing or moving
 * the launcher's data does not help; those show the error where the export was started.
 */
const OWN_NOTICE = new Set([
  'install_instance',
  'repair_instance',
  'space_sweep',
  'space_move_to_disk',
  'space_empty_bin',
  'worlds_export',
  'save_export',
  'server_pack_export',
  'mods_export_pack',
  'export_diagnostics',
]);

/**
 * A command the disk stopped, from the IPC layer: opens "Not enough space" with the
 * error's numbers, and does the same command again once there is room. Only commands
 * with a request (changes the player asked for) are done again, each with a new request ID.
 */
export function diskStopped(
  command: string,
  args: Record<string, unknown> | undefined,
  error: LauncherError,
  again: (command: string, args: Record<string, unknown>) => Promise<unknown>,
) {
  if (OWN_NOTICE.has(command) || state.open !== null) return;
  const { need, free } = spaceOf(error);
  const request = args?.request;
  const repeatable =
    typeof request === 'object' && request !== null && 'requestId' in request && args !== undefined;
  openSpace({
    need,
    free,
    instanceId: null,
    name: null,
    ...(repeatable
      ? {
          retry: () =>
            again(command, {
              ...args,
              request: { ...(request as object), requestId: crypto.randomUUID() },
            }),
        }
      : {}),
  });
}

/** For tests. */
export function resetSpace() {
  set({ open: null, waiting: null, epoch: 0 });
}
