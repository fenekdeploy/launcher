import { useState } from 'react';
import { ipc, isLauncherError } from '../../lib/ipc';
import { useCommand } from '../../lib/useCommand';
import { PinDialog } from './PinDialog';

/**
 * The parent's PIN before another player's files go in: `asked` takes a
 * refusal and, when it is the one for the PIN, opens the PIN dialog and runs
 * `again` once the PIN is right. `dialog` is rendered where the step was started.
 */
export function useParentPin(): {
  asked: (error: unknown, again: () => void) => boolean;
  dialog: React.ReactNode;
} {
  const [again, setAgain] = useState<(() => void) | null>(null);
  const [triesLeft, setTriesLeft] = useState<number | null>(null);
  const unlock = useCommand((requestId: string, pin: string) =>
    ipc.parentalUnlock({ pin }, requestId),
  );
  const asked = (error: unknown, retry: () => void) => {
    if (!isLauncherError(error) || error.safeDetails?.parental !== 'pin') return false;
    setAgain(() => retry);
    return true;
  };
  const close = () => {
    setAgain(null);
    setTriesLeft(null);
  };
  const dialog =
    again === null ? null : (
      <PinDialog
        mode="enter"
        triesLeft={triesLeft}
        pending={unlock.pending}
        error={unlock.error ?? null}
        onClose={close}
        onSubmit={(pin) => {
          void unlock.run(pin).then((answer) => {
            if (answer === undefined) return;
            if (!answer.ok) {
              setTriesLeft(answer.triesLeft);
              return;
            }
            close();
            again();
          });
        }}
      />
    );
  return { asked, dialog };
}
