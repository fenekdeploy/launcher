import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import type { WorldsRoom } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { isolate } from '../mods/helpers';
import styles from './Friends.module.css';
import { myRooms } from './worldAsks';

const t = strings.friends;

/**
 * A request to open a room's world in the chat. Both sides name the world from their
 * own rooms; the one asked goes to the room's page from it, where Open for friends is.
 */
export function WorldOpenCard({
  room,
  from,
  mine,
  onOpen,
}: {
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
        <p className={styles.muted}>{t.openAskUnknown}</p>
      </div>
    );
  }
  const name = isolate(found.name);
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
