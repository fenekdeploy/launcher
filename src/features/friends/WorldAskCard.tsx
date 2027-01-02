import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { ChatMessage, WorldsRoom } from '../../lib/contracts';
import { friendsProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import { worldsErrorText } from '../worlds/useWorlds';
import styles from './Friends.module.css';
import { problemText } from './useFriends';
import { sameWorld, worldInviteBody } from './worldInvite';
import { answered, myRooms } from './worldAsks';

const t = strings.friends;
/** The invite a request gets: a day, one entry (as the service's own default). */
const INVITE_HOURS = 24;
const INVITE_USES = 1;

/** The room a request is for: one the player manages by that name, an open one first. */
function roomFor(list: WorldsRoom[], name: string): WorldsRoom | null {
  const managed = list.filter(
    (room) => (room.role === 'owner' || room.role === 'manager') && sameWorld(room.name, name),
  );
  return managed.find((room) => room.hosting) ?? managed[0] ?? null;
}

/**
 * A request for an invite to a world in the chat. The one asked who manages a room of
 * that name sends a code for it (a day, one entry) with a press; anyone else is told
 * who can. The one who asked sees the request alone.
 */
export function WorldAskCard({
  message,
  name,
  from,
  mine,
  onSent,
}: {
  message: ChatMessage;
  name: string;
  from: string;
  mine: boolean;
  /** The invite sent into the chat, to show at once. */
  onSent: (invite: ChatMessage) => void;
}) {
  const [list, setList] = useState<WorldsRoom[] | null>(null);
  const [sent, setSent] = useState(() => answered.has(message.id));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (mine || sent) return;
    let on = true;
    myRooms().then(
      (next) => {
        if (on) setList(next);
      },
      (e: unknown) => {
        if (on) setError(worldsErrorText(e));
      },
    );
    return () => {
      on = false;
    };
  }, [mine, sent]);

  const room = list === null ? null : roomFor(list, name);
  const send = async () => {
    if (room === null || busy || answered.has(message.id)) return;
    setBusy(true);
    setError(null);
    try {
      let code: string;
      try {
        code = (await ipc.worldsInvite(room.id, INVITE_HOURS, INVITE_USES)).code;
      } catch (e) {
        setError(worldsErrorText(e));
        return;
      }
      try {
        const invite = await ipc.friendsSend(message.room, worldInviteBody(code));
        answered.add(message.id);
        setSent(true);
        onSent(invite);
      } catch (e) {
        setError(problemText(friendsProblem(e)));
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className={styles.card}>
      <p className={styles.cardTitle}>
        {mine
          ? t.youAskedForWorld({ name: isolate(name) })
          : t.askedForWorld({ nick: from, name: isolate(name) })}
      </p>
      {!mine &&
        (sent ? (
          <p className={styles.muted} role="status">
            <Icon name="check" size={16} /> {t.worldAskSent}
          </p>
        ) : list === null ? null : room === null ? (
          <p className={styles.muted}>{t.worldAskCannot}</p>
        ) : (
          <>
            <p className={styles.cardFacts}>
              <span dir="auto">{t.worldAskFacts({ room: isolate(room.name) })}</span>
            </p>
            <div className={styles.inline}>
              <Button
                size="small"
                variant="primary"
                aria-disabled={busy || undefined}
                onClick={() => void send()}
              >
                {t.sendWorldInvite}
              </Button>
            </div>
          </>
        ))}
      {error !== null && <ErrorLine className={styles.error}>{error}</ErrorLine>}
    </div>
  );
}
