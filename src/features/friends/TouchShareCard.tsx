import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import type { TouchFound } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { useAppStore } from '../../lib/store';
import { strings } from '../../lib/strings';
import { TouchPicture } from '../instances/TouchPicture';
import { TouchGotWindow, TouchSaid } from '../instances/TouchWindows';
import { useTouchPictures } from '../instances/useTouchPictures';
import { useTouchUndo } from '../instances/useTouchUndo';
import touch from '../instances/TouchCard.module.css';
import styles from './Friends.module.css';
import { useTouchCode } from './useTouchCode';

/**
 * A layout of a phone's touch buttons a friend sent: its picture, and on a phone
 * "Take a look", which shows it whole and puts it in. The message holds the layout's code
 * alone, so what the card says comes from the core that read it.
 */
export function TouchShareCard({
  code,
  from,
  mine,
}: {
  code: string;
  from: string;
  mine: boolean;
}) {
  const t = strings.touch.chat;
  const found = useTouchCode(code);
  if (found === null) {
    return (
      <div className={styles.card}>
        <p className={styles.cardTitle}>{t.broken}</p>
        {!mine && <p className={styles.muted}>{t.brokenText}</p>}
      </div>
    );
  }
  return (
    <div className={[styles.card, touch.chat].join(' ')}>
      <p className={styles.cardTitle}>{mine ? t.yours : strings.touch.got.from({ name: from })}</p>
      {found === undefined ? <TouchPicture items={null} /> : <Whole found={found} />}
      {found !== undefined && !mine && <Look found={found} from={from} />}
    </div>
  );
}

function Whole({ found }: { found: TouchFound }) {
  const { width, height, pictures } = useTouchPictures(null, [found.layout]);
  return (
    <>
      <TouchPicture items={pictures[0] ?? null} width={width} height={height} />
      <p className={styles.muted}>{strings.touch.ownKeys({ count: found.keys })}</p>
    </>
  );
}

function Look({ found, from }: { found: TouchFound; from: string }) {
  const t = strings.touch.chat;
  const store = useAppStore();
  const [open, setOpen] = useState(false);
  const [undo, setUndo] = useState<number | null>(null);
  const back = useTouchUndo();
  const all = store.status === 'ready' ? store.snapshot.instances : null;
  // "Undo" goes once another layout was put in or the game's editor wrote this one. The
  // list of installations is a new one after either; any of them tells the last change.
  useEffect(() => {
    const any = all?.[0]?.id;
    if (undo === null || any === undefined) return;
    let live = true;
    ipc
      .touchLayout(any)
      .then((now) => {
        if (live && now.undo !== undo) setUndo(null);
      })
      // Not read: pressing "Undo" still says whether it can be done.
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [undo, all]);
  if (!onPhone()) return <p className={styles.muted}>{t.phone}</p>;
  const instances = (all ?? [])
    .filter((one) => one.health === 'ready')
    // The one played last is where a friend's layout most likely goes.
    .sort((a, b) => (b.lastPlayedAt ?? '').localeCompare(a.lastPlayedAt ?? ''));
  return (
    <>
      <div className={styles.inline}>
        <Button
          size="small"
          disabled={back.pending}
          onClick={() => {
            setOpen(true);
          }}
        >
          {t.look}
        </Button>
      </div>
      {undo !== null && (
        <TouchSaid
          undo={undo}
          back={back}
          held={instances.some((one) => one.busy)}
          onUndone={() => {
            setUndo(null);
          }}
        />
      )}
      {open && (
        <TouchGotWindow
          title={strings.touch.got.from({ name: from })}
          found={found}
          instances={instances}
          onClose={() => {
            setOpen(false);
          }}
          onPut={(changed) => {
            back.reset();
            setUndo(changed.undo);
            setOpen(false);
          }}
        />
      )}
    </>
  );
}
