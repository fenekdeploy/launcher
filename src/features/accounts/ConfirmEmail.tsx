import { useState } from 'react';
import { Button } from '../../components/Button';
import { accountProblem, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './ConfirmEmail.module.css';

/**
 * "Confirm your email": the one block shown wherever a service refused
 * the account with `email_not_confirmed` (or would, by `emailVerified`). "Check again"
 * gets a fresh token, which says whether the email is confirmed now; "Resend email" asks
 * the account service for the letter again.
 */
export function ConfirmEmail({
  text = strings.confirmEmail.text,
  onConfirmed,
  onOpenAccounts,
}: {
  /** What waits for the confirmation; a general line by default. */
  text?: string;
  /** Runs once a check finds the email confirmed: the place tries again. */
  onConfirmed?: () => void;
  /** Shows a link to Accounts. */
  onOpenAccounts?: () => void;
}) {
  const a = strings.accounts;
  const [checking, setChecking] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const check = async () => {
    setChecking(true);
    setNote(null);
    try {
      const confirmed = await ipc.launcherAccountRecheck();
      if (confirmed) onConfirmed?.();
      else setNote(a.launcherStillNotConfirmed);
    } catch (e) {
      setNote(a.launcherProblems[accountProblem(e)]);
    } finally {
      setChecking(false);
    }
  };
  const resend = () => {
    setNote(null);
    ipc
      .launcherAccountResendConfirmation()
      .then((problem) => {
        setNote(problem === null ? strings.confirmEmail.resent : a.launcherProblems[problem]);
      })
      .catch(() => {
        setNote(a.launcherProblems.server);
      });
  };
  return (
    <div className={styles.box}>
      <p>{text}</p>
      <div className={styles.actions}>
        <Button
          size="small"
          aria-disabled={checking || undefined}
          onClick={() => {
            if (!checking) void check();
          }}
        >
          {checking ? a.launcherChecking : a.launcherCheck}
        </Button>
        <Button variant="ghost" size="small" onClick={resend}>
          {a.launcherResend}
        </Button>
      </div>
      {note !== null && (
        <p className={styles.note} role="status">
          {note}
        </p>
      )}
      {onOpenAccounts !== undefined && (
        <button type="button" className={styles.link} onClick={onOpenAccounts}>
          {strings.confirmEmail.openAccounts}
        </button>
      )}
    </div>
  );
}
