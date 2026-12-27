import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { WorldsRoom } from '../../lib/contracts';
import { gameVersionName } from '../../lib/format';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import styles from './Friends.module.css';
import { myRooms } from './worldAsks';

const t = strings.friends;

/**
 * A card about a room both sides are in: a request to open its world (`open`), or a call
 * into it (`call`). Both sides name the world from their own rooms and go to the room's
 * page from the card.
 */
export function WorldOpenCard({
  about,
  room,
  from,
  mine,
  onOpen,
}: {
  about: 'open' | 'call';
  room: string;
  from: string;
  mine: boolean;
  /** Shows the room in Worlds. */
  onOpen: (room: string) => void;
}) {
  const [list, setList] = useState<WorldsRoom[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let on = true;
    myRooms().then(
      (next) => {
        if (on) setList(next);
      },
      () => {
        if (on) setFailed(true);
      },
    );
    return () => {
      on = false;
    };
  }, []);

  if (list === null && !failed) return <div className={styles.card} />;
  const found = list?.find((r) => r.id === room) ?? null;
  if (found === null) {
    return (
      <div className={styles.card}>
        <p className={styles.muted}>
          {about === 'call' ? strings.worlds.problems.not_found : t.openAskUnknown}
        </p>
      </div>
    );
  }
  const name = isolate(found.name);
  if (about === 'call') {
    const version = gameVersionName(found.minecraft);
    return (
      <div className={styles.card}>
        <p className={styles.cardTitle}>
          {mine ? t.youInvitedWorld : t.invitedToWorld({ nick: from })}
        </p>
        <p className={styles.cardFacts}>
          <span dir="auto">
            {found.mods === null
              ? t.worldFacts({ name: found.name, version })
              : t.worldFactsMods({ name: found.name, version, mods: found.mods })}
          </span>
        </p>
        <div className={styles.inline}>
          <Button
            size="small"
            variant={mine ? 'ghost' : 'primary'}
            onClick={() => {
              onOpen(room);
            }}
          >
            {t.openRoom}
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className={styles.card}>
      <p className={styles.cardTitle}>
        {mine ? t.youAskedToOpen({ name }) : t.askedToOpen({ nick: from, name })}
      </p>
      {!mine && (
        <div className={styles.inline}>
          <Button
            size="small"
            variant="primary"
            onClick={() => {
              onOpen(room);
            }}
          >
            <Icon name="worlds" size={16} />
            {t.toWorld}
          </Button>
        </div>
      )}
    </div>
  );
}
