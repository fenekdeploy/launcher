import type { WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/** The player's rooms are read again after this long. */
const ROOMS_HOLD_MS = 30_000;

let rooms: { at: number; list: Promise<WorldsRoom[]> } | null = null;
/** Requests for an invite answered while the launcher runs, by message: one invite each. */
export const answered = new Set<number>();

/** The player's rooms, read at most once in a while for all the requests in a chat. */
export function myRooms(): Promise<WorldsRoom[]> {
  if (rooms === null || Date.now() - rooms.at >= ROOMS_HOLD_MS) {
    const list = ipc.worldsRooms();
    rooms = { at: Date.now(), list };
    list.catch(() => {
      rooms = null;
    });
  }
  return rooms.list;
}

/** Forgets the rooms and answers, for tests. */
export function forgetAsks(): void {
  rooms = null;
  answered.clear();
}
