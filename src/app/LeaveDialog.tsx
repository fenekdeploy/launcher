import { useEffect } from 'react';
import { Button } from '../components/Button';
import { Dialog } from '../components/Dialog';
import dialog from '../components/Dialog.module.css';
import { ipc, onUnsavedClose } from '../lib/ipc';
import { strings } from '../lib/strings';
import { leaveAnswers, leaveGuarded, useLeaveQuestion } from '../lib/unsaved';

/**
 * "Save the changes?": leaving a settings section with changes not saved,
 * for another section, another screen or by closing the window. In the same window,
 * with no words beyond the question.
 */
export function LeaveDialog() {
  const { open, answering } = useLeaveQuestion();
  const t = strings.unsaved;

  // The window's close button: the core held the close back and asks here.
  useEffect(
    () =>
      onUnsavedClose(() => {
        leaveGuarded(() => ipc.closeMainWindow().catch(() => undefined));
      }),
    [],
  );

  if (!open) return null;
  return (
    <Dialog title={t.title} closable={!answering} onClose={leaveAnswers.stay}>
      <div className={dialog.actions}>
        <Button
          variant="primary"
          size="small"
          aria-disabled={answering || undefined}
          onClick={() => {
            void leaveAnswers.save();
          }}
        >
          {t.save}
        </Button>
        <Button
          size="small"
          aria-disabled={answering || undefined}
          onClick={() => {
            void leaveAnswers.discard();
          }}
        >
          {t.discard}
        </Button>
        <Button size="small" aria-disabled={answering || undefined} onClick={leaveAnswers.stay}>
          {t.stay}
        </Button>
      </div>
    </Dialog>
  );
}
