import { useEffect, useState } from 'react';
import { Switch } from '../../components/Switch';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { WorldsRoom } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { numberLocale, strings } from '../../lib/strings';
import { PlayerHead, Presence } from '../friends/People';
import { showChat } from '../friends/showChat';
import { useAction } from '../friends/useAction';
import { useFriends } from '../friends/useFriends';
import { worldOpenBody } from '../friends/worldInvite';
import { isolate } from '../mods/helpers';
import { usePlayerHeads } from '../skins/usePlayerHeads';
import { openings, usualHours } from './roomTimes';
import type { ReadActivity } from './useWorldsActivity';
import styles from './RoomWaiting.module.css';

const t = strings.worlds.waiting;

/** Requests to open sent while the launcher runs, by room: the button says it was. */
const askedToOpen = new Set<string>();

/** An hour of the day as the language writes a time: `19:00`, `7:00 PM`. */
function clock(hour: number): string {
  const at = new Date(2000, 0, 1, hour, 0);
  return new Intl.DateTimeFormat(numberLocale(), { hour: 'numeric', minute: '2-digit' }).format(at);
}

interface Props {
  room: WorldsRoom;
  /** Whether its world is open now, and how many play; asleep when kept open. */
  open: { open: boolean; online: number; sleeping?: boolean };
  /** The room's feed. */
  feed: ReadActivity;
}

/**
 * Where a member stands with a world kept on someone else's computer (variant 1,
 * "Waiting for it to open"): who opens it and whether they are here, when it is usually open,
 * and a message to them or a request to open it in their chat.
 */
export function RoomWaiting({ room, open, feed }: Props) {
  const friends = useFriends();
  const heads = usePlayerHeads([room.ownerNick]);
  const action = useAction();
  const [asked, setAsked] = useState(() => askedToOpen.has(room.id));
  // Told when the world opens: null while it is read, or when it cannot be.
  const [watched, setWatched] = useState<boolean | null>(null);
  const [watching, setWatching] = useState(false);
  useEffect(() => {
    let on = true;
    ipc
      .worldsWatched()
      .then((list) => {
        if (on) setWatched(Array.isArray(list) && list.includes(room.id));
      })
      .catch(() => undefined);
    return () => {
      on = false;
    };
  }, [room.id]);
  const watch = (next: boolean) => {
    if (watching) return;
    setWatching(true);
    ipc
      .worldsWatch(room.id, next)
      .then((list) => {
        setWatched(list.includes(room.id));
      })
      .catch(() => undefined)
      .finally(() => {
        setWatching(false);
      });
  };
  const owner = isolate(room.ownerNick);
  // Kept open and asleep: "Join" wakes it, nothing to ask or wait for.
  const asleep = !open.open && open.sleeping === true;
  const title = open.open
    ? t.openTitle({ online: open.online, max: room.maxPlayers })
    : asleep
      ? t.sleepingTitle
      : t.closedTitle({ owner });
  const friend =
    friends?.signedIn === true ? friends.friends.find((f) => f.id === room.owner) : undefined;
  const usual =
    feed.events === null ? null : usualHours(openings(feed.events, room.hosting, feed.at));

  const write = () => {
    if (friend === undefined || action.pending) return;
    void action
      .run(() => ipc.friendsOpenDirect(friend.id))
      .then((chat) => {
        if (chat !== null) showChat(chat);
      });
  };

  const ask = () => {
    if (friend === undefined || action.pending || asked) return;
    void action
      .run(async () => {
        const chat = await ipc.friendsOpenDirect(friend.id);
        await ipc.friendsSend(chat, worldOpenBody(room.id));
        return chat;
      })
      .then((chat) => {
        if (chat === null) return;
        askedToOpen.add(room.id);
        setAsked(true);
      });
  };

  return (
    <section className={styles.card} aria-label={title} data-open={open.open ? 'true' : undefined}>
      <span className={styles.head}>
        <PlayerHead nick={room.ownerNick} heads={heads} size={56} />
        {friend !== undefined && (
          <span
            className={styles.dot}
            data-online={friend.online ? 'true' : undefined}
            aria-hidden="true"
          />
        )}
      </span>
      <div className={styles.text}>
        <h3 className={styles.title}>{title}</h3>
        <p className={styles.muted}>
          {open.open
            ? t.openText({ owner })
            : asleep
              ? t.sleepingText({ owner })
              : t.closedText({ owner })}
        </p>
        <p className={styles.facts}>
          {friend !== undefined && <Presence person={friend} />}
          {usual !== null && !open.open && !asleep && (
            <span className={styles.usual}>
              <Icon name="clock" size={16} />
              {t.usual({ from: clock(usual.from), to: clock(usual.to) })}
            </span>
          )}
        </p>
        {friend === undefined && friends?.signedIn === true && !open.open && (
          <p className={styles.muted}>{t.notFriend({ owner })}</p>
        )}
      </div>
      {(friend !== undefined || (!open.open && !asleep && watched !== null)) && (
        <div className={styles.actions}>
          {friend !== undefined && (
            <div className={styles.buttons}>
              <Button aria-disabled={action.pending || undefined} onClick={write}>
                <Icon name="chat" size={18} />
                {t.write}
              </Button>
              {!open.open && !asleep && (
                <Button
                  variant="primary"
                  aria-disabled={action.pending || asked || undefined}
                  onClick={ask}
                >
                  <Icon
                    name={asked ? 'check' : 'send'}
                    size={18}
                    className={asked ? undefined : styles.mirror}
                  />
                  {t.askOpen}
                </Button>
              )}
            </div>
          )}
          {!open.open && !asleep && watched !== null && (
            <Switch label={t.notify} checked={watched} pending={watching} onChange={watch} />
          )}
          <p className={styles.live} role="status">
            {asked && !open.open ? t.asked({ owner }) : ''}
          </p>
          {action.error !== null && (
            <p className={styles.error} role="alert">
              {action.error}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
