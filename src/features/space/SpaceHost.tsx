// "Not enough space", once for the whole window: the dialog when it is open,
// the install that goes on by itself once there is room, and the old copy a move to
// another disk left, freed at the next start without asking.
import { useEffect } from 'react';
import type { AppSnapshot, DataPlace } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { SpaceDialog } from './SpaceDialog';
import { closeSpace, stopWaiting, useSpace } from './spaceStore';

/** How often the free space is read while an install waits for room. */
const EVERY_MS = 3000;

export function SpaceHost({
  snapshot,
  onOpenBackups,
}: {
  snapshot: AppSnapshot | null;
  onOpenBackups: () => void;
}) {
  const { open, waiting } = useSpace();

  // The old copy of a move made for room goes at once.
  useEffect(() => {
    ipc.getDataPlace().then(
      // A test's or an older core's answer may be empty.
      (place: DataPlace | null) => {
        if (place?.leftover?.auto === true) void ipc.freeOldData(false).catch(() => undefined);
      },
      () => undefined,
    );
  }, []);

  const busy = snapshot === null || snapshot.activeOperation !== null;
  const waitingId = waiting?.instanceId ?? null;
  const retry = waiting?.retry;
  const update = waiting?.update !== undefined;
  const need = waiting?.need ?? null;
  const until = waiting?.until ?? 0;
  useEffect(() => {
    if ((waitingId === null && retry === undefined && !update) || need === null || busy) return;
    let live = true;
    const timer = window.setInterval(() => {
      if (Date.now() > until) {
        stopWaiting();
        return;
      }
      // The update knows its own disk, and goes on by itself once asked with room there.
      const room = update
        ? ipc.updateSpace().then((space) => space === null)
        : ipc.spaceFree().then((free) => free !== null && free >= need);
      room.then(
        (enough) => {
          if (!live || !enough) return;
          live = false;
          stopWaiting();
          closeSpace();
          void ipc.spaceContinued().catch(() => undefined);
          if (retry !== undefined) void retry().catch(() => undefined);
          else if (waitingId !== null) void ipc.installInstance(waitingId).catch(() => undefined);
        },
        () => undefined,
      );
    }, EVERY_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [waitingId, retry, update, need, until, busy]);

  // Another install or a game started: this one no longer waits. The window's own
  // clearing holds the data folder ("relocate"): the install waits on through it, and
  // `busy` keeps it from starting before the clearing is done.
  const other = snapshot?.activeOperation ?? null;
  const otherWork = other !== null && other.kind !== 'relocate';
  useEffect(() => {
    if (otherWork && waitingId !== null) stopWaiting();
  }, [otherWork, waitingId]);

  if (open === null) return null;
  return <SpaceDialog ask={open} onClose={closeSpace} onOpenBackups={onOpenBackups} />;
}
