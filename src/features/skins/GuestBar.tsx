import type { Ref } from 'react';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import type { LauncherAccountView } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { LauncherSignIn } from '../accounts/LauncherSignIn';
import styles from './Skins.module.css';

interface Props {
  account: LauncherAccountView;
  /** Holds the sign-in buttons: the screen takes the player there when keeping or
   * wearing needs the account. */
  buttonsRef: Ref<HTMLDivElement>;
  /** Runs before the account's window opens: what is tried on goes with it. */
  onOpen: () => void;
}

/**
 * The Skins tab's one line before the launcher account: everything can be
 * tried on, and keeping and wearing need the account. One signed out keeps the
 * wardrobe's look and is asked to sign in again.
 */
export function GuestBar({ account, buttonsRef, onOpen }: Props) {
  const t = strings.accounts.skins.guest;
  const again = account.needsSignIn;
  const title =
    again && account.problem !== null
      ? strings.accounts.launcherProblems[account.problem]
      : t.title;
  return (
    <section className={styles.guestBar} aria-label={title}>
      <span className={styles.guestIcon} aria-hidden="true">
        <Icon name={again ? 'key' : 'skins'} size={20} />
      </span>
      <p className={styles.guestTitle}>
        <span dir="auto">{title}</span>
        <HelpTip label={title}>{again ? t.againHelp : t.help}</HelpTip>
      </p>
      <div ref={buttonsRef} className={styles.guestActions}>
        <LauncherSignIn account={account} onOpen={onOpen} problemShown />
      </div>
    </section>
  );
}
