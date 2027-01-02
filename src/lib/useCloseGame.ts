import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { ipc } from './ipc';
import { appStore } from './store';

/** The run of this installation's game while it plays. */
function runningGame(instanceId: string): string | null {
  const state = appStore.getState();
  const run = state.status === 'ready' ? state.snapshot.currentRun : null;
  return run !== null && run.kind === 'game' && run.instanceId === instanceId ? run.runId : null;
}

/** Whether this installation's game has its window and can be asked to close now. */
function upGame(instanceId: string): boolean {
  const state = appStore.getState();
  const run = state.status === 'ready' ? state.snapshot.currentRun : null;
  return (
    run !== null &&
    run.kind === 'game' &&
    run.instanceId === instanceId &&
    (run.state === 'running' || run.state === 'stopping')
  );
}

/** The game holds its installation a moment longer than its run lasts. */
function heldByGame(instanceId: string): boolean {
  const state = appStore.getState();
  const active = state.status === 'ready' ? state.snapshot.activeOperation : null;
  return (
    runningGame(instanceId) !== null ||
    (active !== null && active.kind === 'launch' && active.instanceId === instanceId)
  );
}

/** The run of this installation's game when it was asked to close and has been quiet too
 * long: the same question as everywhere else in the launcher. */
function overdueGame(instanceId: string): string | null {
  const state = appStore.getState();
  const run = state.status === 'ready' ? state.snapshot.currentRun : null;
  return run !== null &&
    run.kind === 'game' &&
    run.instanceId === instanceId &&
    run.state === 'stopping' &&
    run.stopOverdue === true
    ? run.runId
    : null;
}

/** The launch of this installation's game under way, before it has a run. */
function launching(instanceId: string): string | null {
  const state = appStore.getState();
  const active = state.status === 'ready' ? state.snapshot.activeOperation : null;
  return active !== null && active.kind === 'launch' && active.instanceId === instanceId
    ? active.operationId
    : null;
}

/**
 * Closes an installation's game with a save for something that cannot go beside it, and
 * hears `onClosed` once the game let go of its files (and `released`, when more has to end
 * with it). A game that cannot close with a save, or has been quiet too long while closing,
 * leaves `unsaved`: the next `close` with `now` stops it at once and loses what is not
 * saved, and `wait` gives it more time. A game still starting has its launch cancelled.
 */
export function useCloseGame({
  instanceId,
  released = true,
  onClosed,
  onError,
}: {
  instanceId: string;
  released?: boolean;
  onClosed: () => void;
  onError: (error: unknown) => void;
}) {
  const playing = useSyncExternalStore(appStore.subscribe, () => runningGame(instanceId));
  const held = useSyncExternalStore(appStore.subscribe, () => heldByGame(instanceId));
  const overdue = useSyncExternalStore(appStore.subscribe, () => overdueGame(instanceId));
  const up = useSyncExternalStore(appStore.subscribe, () => upGame(instanceId));
  const [closing, setClosing] = useState<{ run: string | null; how: 'save' | 'now' } | null>(null);
  const [asked, setAsked] = useState<string | null>(null);
  /** A start was called off: should it get its window after all, it is asked to close. */
  const [calledOff, setCalledOff] = useState(false);
  // Counts the tries: a late answer to an earlier one is dropped.
  const tries = useRef(0);

  const forget = () => {
    tries.current += 1;
    setClosing(null);
    setAsked(null);
    setCalledOff(false);
  };
  /** Still starting: nothing to save yet, so the start is called off. */
  const callOff = () => {
    const launch = launching(instanceId);
    if (launch === null) return;
    const mine = tries.current;
    setCalledOff(true);
    ipc.cancelOperation(launch).catch((e: unknown) => {
      if (mine !== tries.current) return;
      setClosing(null);
      onError(e);
    });
  };
  /** Asks the game of `run` to close; an answer to an earlier try is dropped. */
  const stop = (run: string, how: 'save' | 'now') => {
    const mine = tries.current;
    ipc
      .stopGame(run, how)
      .then((answer) => {
        if (mine !== tries.current) return;
        if (answer === 'ask') {
          setClosing(null);
          setAsked(run);
        } else if (answer === 'none') {
          // No window to close yet: the game is still starting.
          callOff();
        }
      })
      .catch((e: unknown) => {
        if (mine !== tries.current) return;
        setClosing(null);
        onError(e);
      });
  };
  const close = (how: 'save' | 'now') => {
    forget();
    setClosing({ run: playing, how });
    if (playing !== null) stop(playing, how);
    else callOff();
  };
  /** "Keep waiting": the game that is closing gets its time again. */
  const wait = () => {
    if (playing === null) return;
    ipc.stopGame(playing, 'wait').catch(onError);
  };

  const closed = useRef(onClosed);
  useEffect(() => {
    closed.current = onClosed;
  });
  const gone = !held && released;
  useEffect(() => {
    if (closing === null) return;
    if (gone) closed.current();
  }, [closing, gone]);
  // A start called off too late has its window by now: it is closed with a save like any
  // other.
  const started = closing !== null && calledOff && up && playing !== null;
  useEffect(() => {
    if (started) stop(playing, 'save');
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once, when the window is up
  }, [started]);

  const unsaved: 'ask' | 'overdue' | null =
    asked !== null && asked === playing
      ? 'ask'
      : closing?.how === 'save' && overdue !== null && overdue === playing
        ? 'overdue'
        : null;
  return {
    playing: playing !== null,
    closing: closing !== null && unsaved === null,
    unsaved,
    close,
    wait,
    /** Drops a closing under way: nothing follows it. */
    forget,
  };
}
