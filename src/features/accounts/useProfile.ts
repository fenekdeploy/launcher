import { useEffect, useState } from 'react';
import type { Closet, FriendPerson, WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { useFriends } from '../friends/useFriends';
import { closetOf } from '../skins/closet';
import { onOwnSkinChanged } from '../skins/ownSkin';

/** The last wardrobe read this run: Accounts shown again draws it at once while it asks
 * anew, so the figure does not flash the standard skin first. */
let last: { owner: string; closet: Closet } | null = null;

/** Forgets the wardrobe read this run (tests start afresh). */
export function forgetCloset() {
  last = null;
}

/** The wardrobe of `owner` (the signed-in nick) as the core keeps it, read again when
 * the worn skin changes; null while it is not known (or cannot be read). */
export function useCloset(owner: string | null): Closet | null {
  const [shown, setShown] = useState<{ owner: string; closet: Closet } | null>(() =>
    last !== null && last.owner === owner ? last : null,
  );
  const [changes, setChanges] = useState(0);
  useEffect(
    () =>
      onOwnSkinChanged(() => {
        setChanges((n) => n + 1);
      }),
    [],
  );
  useEffect(() => {
    if (owner === null) return;
    let live = true;
    ipc
      .skinsWardrobe()
      .then((next: unknown) => {
        const closet = closetOf(next);
        if (closet === null) return;
        last = { owner, closet };
        if (live) setShown(last);
      })
      // Only a line on the tile: it says the standard look.
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [owner, changes]);
  return owner !== null && shown?.owner === owner ? shown.closet : null;
}

/** Friends of the signed-in account for the tiles and the column; null until read. */
export function useProfileFriends(): { friends: FriendPerson[] | null; incoming: number } {
  const view = useFriends();
  return {
    friends: view === null || !view.signedIn ? null : view.friends,
    incoming: view?.incoming.length ?? 0,
  };
}

/** The rooms read last this run and the account they are of: the Worlds tile shows
 * them at once on a return, never for another account. */
let lastRooms: { owner: string; rooms: WorldsRoom[] } | null = null;

/** Forgets the rooms read this run (tests start afresh). */
export function forgetProfileRooms() {
  lastRooms = null;
}

/** The rooms of worlds with friends that `owner` (the signed-in launcher account) is
 * in, read again when the account changes; null while not known. */
export function useProfileRooms(owner: string | null): WorldsRoom[] | null {
  const [shown, setShown] = useState<{ owner: string; rooms: WorldsRoom[] } | null>(() =>
    lastRooms !== null && lastRooms.owner === owner ? lastRooms : null,
  );
  useEffect(() => {
    if (owner === null) return;
    let live = true;
    ipc
      .worldsRooms()
      .then((rooms) => {
        lastRooms = { owner, rooms };
        if (live) setShown(lastRooms);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [owner]);
  return owner !== null && shown?.owner === owner ? shown.rooms : null;
}
