import { Icon } from '../components/Icon';
import { ipc } from '../lib/ipc';
import { strings } from '../lib/strings';
import styles from './App.module.css';

/**
 * Our community Discord server in the rail, a card like Earn's: its name and
 * what it is for, opening the invite in the browser. Shown while the server is open
 * (`discordCommunity`, signed data) and never under parental control.
 */
export function RailDiscord() {
  const t = strings.nav;
  return (
    <button
      type="button"
      className={[styles.navItem, styles.earnCard].join(' ')}
      title={`${t.discord}: ${t.discordLine}`}
      onClick={() => {
        void ipc.openExternal('discord').catch(() => undefined);
      }}
    >
      <Icon name="discord" size={22} className={styles.earnIcon} />
      <span className={styles.navLabel}>
        <span className={styles.earnName}>{t.discord}</span>
        <span className={styles.earnLine}>{t.discordLine}</span>
      </span>
    </button>
  );
}
