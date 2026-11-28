import { useEffect, useState } from 'react';
import type {
  WorldsActivity as Activity,
  WorldsActivityKind,
  WorldsRoom,
} from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { language } from '../../lib/strings';

const KINDS: readonly WorldsActivityKind[] = [
  'created',
  'joined',
  'left',
  'removed',
  'banned',
  'opened',
  'closed',
  'came',
  'went',
  'advancement',
  'goal',
  'challenge',
  'quest',
  'quests',
];
const NICK = /^[A-Za-z0-9_]{3,16}$/;
/**
 * The kinds that name a player and carry a title: an advancement, a quest
 * done, or the count of quests done at once.
 */
const ADVANCEMENTS: readonly WorldsActivityKind[] = [
  'advancement',
  'goal',
  'challenge',
  'quest',
  'quests',
];
/** A count of quests, as the core keeps it. */
const COUNT = /^[1-9][0-9]{0,3}$/;

/** What the core sent, as far as it can be told: a known kind, a time, a nick or none. */
function told(event: Activity): boolean {
  return (
    KINDS.includes(event.kind) &&
    Number.isFinite(event.at) &&
    event.at > 0 &&
    (event.nick === null || NICK.test(event.nick)) &&
    (!ADVANCEMENTS.includes(event.kind) ||
      (event.nick !== null && typeof event.title === 'string' && event.title !== '')) &&
    (event.kind !== 'quests' || COUNT.test(event.title ?? ''))
  );
}

/** A room's feed and when it was read (Unix seconds): a world open then is open until then. */
export interface ReadActivity {
  events: Activity[] | null;
  at: number;
}

/**
 * The feed of the player's rooms, or of one: read again when a room opens, closes,
 * fills or changes members. Null while it is read and when the service cannot tell it.
 * `skip` reads nothing.
 */
export function useWorldsActivity(rooms: WorldsRoom[], room?: string, skip = false): ReadActivity {
  const [read, setRead] = useState<ReadActivity>({ events: null, at: 0 });
  const changed = rooms.map((r) => [r.id, r.updated, r.hosting, r.online].join(':')).join(' ');
  const lang = language();
  useEffect(() => {
    if (skip) return undefined;
    let on = true;
    ipc
      .worldsActivity(room, lang)
      .then((list) => {
        if (on) {
          setRead({
            events: Array.isArray(list) ? list.filter(told) : [],
            at: Math.floor(Date.now() / 1000),
          });
        }
      })
      .catch(() => {
        if (on) setRead({ events: null, at: 0 });
      });
    return () => {
      on = false;
    };
  }, [room, changed, skip, lang]);
  return read;
}
