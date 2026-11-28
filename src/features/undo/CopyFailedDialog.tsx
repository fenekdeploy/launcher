import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { strings } from '../../lib/strings';
import { askingNow, onAsking, type Asking } from './copyGuard';
import styles from './Undo.module.css';

const t = strings.undoChange;

/** The question "The worlds could not be copied", once for the whole window. */
export function CopyFailedDialog() {
  const [shown, setShown] = useState<Asking | null>(askingNow);
  const cancel = useRef<HTMLButtonElement>(null);
  const bodyId = useId();
  useEffect(
    () =>
      onAsking(() => {
        setShown(askingNow());
      }),
    [],
  );
  if (shown === null) return null;
  return (
    <Dialog
      title={t.copyFailedTitle}
      describedBy={bodyId}
      initialFocus={cancel}
      onClose={() => {
        shown.answer(false);
      }}
    >
      <div id={bodyId} className={styles.body}>
        <p>{shown.reason}</p>
        <p className={styles.muted}>{t.copyFailedHint}</p>
      </div>
      <div className={styles.actions}>
        <Button
          variant="primary"
          onClick={() => {
            shown.answer(true);
          }}
        >
          {t.withoutCopy}
        </Button>
        <Button
          ref={cancel}
          onClick={() => {
            shown.answer(false);
          }}
        >
          {t.cancel}
        </Button>
      </div>
    </Dialog>
  );
}
