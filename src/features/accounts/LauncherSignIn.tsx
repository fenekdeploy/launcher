import { Button } from '../../components/Button';
import { LoadingGrid } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import type { LauncherAccountView } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import styles from './Accounts.module.css';
import { Icon } from '../../components/Icon';
import { useLauncherPhone } from './useLauncherPhone';
import { useLauncherWindow } from './useLauncherWindow';

const a = strings.accounts;

interface Props {
  account: LauncherAccountView;
  /** The sign-in button's own words, such as "Sign in and wear". */
  signInLabel?: string | undefined;
  /** Runs before the account's window opens, either way in. */
  onOpen?: (() => void) | undefined;
  /** The screen already says why the account is signed out, beside these buttons. */
  problemShown?: boolean | undefined;
}

/**
 * Sign in to the launcher account, or create one, right on a screen that needs it
 * the account's own window opens, and the screen says beside the buttons while
 * it is open, and under them what went wrong.
 */
export function LauncherSignIn({ account, signInLabel, onOpen, problemShown = false }: Props) {
  const open = useLauncherWindow();
  const phone = useLauncherPhone(account);
  const busy = account.signingIn || open.pending;
  const run = (screen: 'login' | 'register') => {
    onOpen?.();
    void open.run(screen);
  };
  return (
    <div className={styles.signInHere}>
      <div className={styles.actions}>
        <Button
          variant="primary"
          disabled={busy}
          onClick={() => {
            run('login');
          }}
        >
          {signInLabel ?? a.launcherSignIn}
        </Button>
        {!account.needsSignIn && (
          <Button
            disabled={busy}
            onClick={() => {
              run('register');
            }}
          >
            {a.launcherRegister}
          </Button>
        )}
        {phone.open !== undefined && (
          <Button
            variant="ghost"
            disabled={busy}
            onClick={() => {
              onOpen?.();
              phone.open?.();
            }}
          >
            <Icon name="phone" size={16} />
            {strings.phoneSignIn.launcherButton}
          </Button>
        )}
        <SignInWait waiting={account.signingIn} />
      </div>
      {account.problem !== null && !problemShown && (
        <Notice tone="warning">{a.launcherProblems[account.problem]}</Notice>
      )}
      {open.error !== null && <Notice tone="danger">{open.error}</Notice>}
      {phone.window}
    </div>
  );
}

/**
 * "Waiting for the account's window", beside its buttons, so the card does not grow
 * while the window is open; the same live region whether it says
 * anything or not. "Cancel" gives the buttons back when the browser's tab was closed.
 */
export function SignInWait({ waiting }: { waiting: boolean }) {
  return (
    <>
      <span className={styles.signInWait} role="status">
        {waiting && (
          <>
            <LoadingGrid />
            <span>{a.launcherWaiting}</span>
          </>
        )}
      </span>
      {waiting && <CancelSignIn />}
    </>
  );
}

/** Stops waiting for the account's window or the browser. */
export function CancelSignIn() {
  return (
    <Button
      size="small"
      onClick={() => {
        void ipc.launcherAccountCancel().catch(() => undefined);
      }}
    >
      {a.launcherCancel}
    </Button>
  );
}
