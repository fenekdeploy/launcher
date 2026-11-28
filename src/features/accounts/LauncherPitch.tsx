import { type ReactNode, useId } from 'react';
import { Button } from '../../components/Button';
import { Icon, type IconName } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { SkinPreview } from '../skins/SkinPreview';
import fox from '../skins/showcase/fox.png?inline';
import styles from './Accounts.module.css';
import { SignInWait } from './LauncherSignIn';

const a = strings.accounts;
const h = a.hero;

/** What the account gives; read when drawn, in the language chosen then. */
const perks = (): readonly { icon: IconName; title: string; text: string }[] => [
  { icon: 'skins', title: h.perkSkinTitle, text: h.perkSkinText },
  { icon: 'chat', title: h.perkFriendsTitle, text: h.perkFriendsText },
  { icon: 'worlds', title: h.perkWorldsTitle, text: h.perkWorldsText },
  { icon: 'cloud', title: h.perkEverywhereTitle, text: h.perkEverywhereText },
];

/**
 * The launcher account before it is signed in (Accounts variant 1): first on the
 * screen and outlined, what it gives, a figure as friends would see it, and Create and
 * Sign in, which open its own window.
 */
export function LauncherPitch({
  busy,
  waiting = false,
  onRegister,
  onLogin,
  onPhone,
  children,
}: {
  /** Its window is open or opening. */
  busy: boolean;
  /** Its window is open: said beside the buttons. */
  waiting?: boolean;
  onRegister: () => void;
  onLogin: () => void;
  /** Sign in from a phone; not offered without it. */
  onPhone?: (() => void) | undefined;
  /** What the window is doing, and problems. */
  children?: ReactNode;
}) {
  const titleId = useId();
  return (
    <section className={styles.hero} aria-labelledby={titleId}>
      <div className={styles.heroBody}>
        <h3 id={titleId} className={styles.heroTitle}>
          {a.launcherTitle}
        </h3>
        <ul className={styles.perks}>
          {perks().map((perk) => (
            <li key={perk.icon} className={styles.perk}>
              <span className={styles.perkIcon} aria-hidden="true">
                <Icon name={perk.icon} size={20} />
              </span>
              <span className={styles.perkText}>
                <strong>{perk.title}</strong>
                <span>{perk.text}</span>
              </span>
            </li>
          ))}
        </ul>
        <div className={styles.actions}>
          <Button variant="primary" disabled={busy} onClick={onRegister}>
            {a.launcherRegister}
          </Button>
          <Button disabled={busy} onClick={onLogin}>
            {a.launcherSignIn}
          </Button>
          {onPhone !== undefined && (
            <Button variant="ghost" disabled={busy} onClick={onPhone}>
              <Icon name="phone" size={16} />
              {strings.phoneSignIn.launcherButton}
            </Button>
          )}
          <SignInWait waiting={waiting} />
        </div>
        {children}
      </div>
      <div className={styles.preview} aria-hidden="true">
        <span className={styles.previewCaption}>{h.previewTitle}</span>
        <span className={styles.figure}>
          <SkinPreview
            src={fox}
            kind="skin"
            slim={false}
            width={64}
            height={64}
            frames={1}
            frameMs={[]}
            frame={0}
            label=""
          />
        </span>
        <strong className={styles.previewNick}>{h.previewNick}</strong>
        <span className={styles.previewOnline}>
          <span className={styles.onlineDot} />
          {h.previewOnline}
        </span>
      </div>
    </section>
  );
}
