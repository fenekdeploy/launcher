import type { FriendsView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';

/**
 * The chat of two with `friend`: the one the view already has, at once, else the one
 * the core finds or makes (a call to the service).
 */
export function openDirect(view: FriendsView, friend: string): Promise<string> {
  const known = view.rooms.find(
    (room) => room.kind === 'direct' && room.members.some((member) => member.id === friend),
  );
  return known !== undefined ? Promise.resolve(known.id) : ipc.friendsOpenDirect(friend);
}
