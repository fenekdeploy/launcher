import { useEffect, useId } from 'react';
import { Button } from '../components/Button';
import { Dialog } from '../components/Dialog';
import { ipc, onUnsavedClose } from '../lib/ipc';
import { strings } from '../lib/strings';
import { closeGuarded, leaveAnswers, useLeaveQuestion } from '../lib/unsaved';
import styles from './LeaveDialog.module.css';

/**
 * "Save the changes?": leaving a settings section with changes not saved,
 * for another section, another screen or by closing the window. Under the question, the
 * fields not saved when the screen names them; on a phone it rises as a sheet with one
 * wide answer a line.
 */
export function LeaveDialog() {
  const { open, answering, what } = useLeaveQuestion();
  const t = strings.unsaved;
  const whatId = useId();

  // The window's close button or the tray's Quit: the core held it back and asks here.
  useEffect(
    () =>
      onUnsavedClose((quit) => {
        closeGuarded(() =>
          quit
            ? ipc.requestQuit('quit').then(
                () => undefined,
                () => undefined,
              )
            : ipc.closeMainWindow().catch(() => undefined),
        );
      }),
    [],
  );

  if (!open) return null;
  return (
    <Dialog
      sheet
      title={t.title}
      closable={!answering}
      onClose={leaveAnswers.stay}
      describedBy={what.length > 0 ? whatId : undefined}
    >
      {what.length > 0 && (
        <ul id={whatId} className={styles.what} aria-label={t.which}>
          <li aria-hidden="true" className={styles.whatLabel}>
            {t.which}
          </li>
          {what.map((name) => (
            <li key={name}>{name}</li>
          ))}
        </ul>
      )}
      <div className={styles.answers}>
        <Button
          variant="primary"
          aria-disabled={answering || undefined}
          onClick={() => {
            void leaveAnswers.save();
          }}
        >
          {t.save}
        </Button>
        <Button
          aria-disabled={answering || undefined}
          onClick={() => {
            void leaveAnswers.discard();
          }}
        >
          {t.discard}
        </Button>
        <Button
          variant="ghost"
          className={styles.stay}
          aria-disabled={answering || undefined}
          onClick={leaveAnswers.stay}
        >
          {t.stay}
        </Button>
      </div>
    </Dialog>
  );
}
