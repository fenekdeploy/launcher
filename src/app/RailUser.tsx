import { SkinHead } from '../components/SkinHead';
import type { AccountSummary, OperationKind } from '../lib/contracts';
import { strings } from '../lib/strings';
import { defaultPlayer, playerName } from '../features/accounts/players';
import { useMicrosoftHeads } from '../features/accounts/useMicrosoftHeads';
import { useOwnSkin } from '../features/skins/useOwnSkin';
import styles from './App.module.css';
import { QuitControl } from './QuitControl';

/** Who plays by default, with their skin's head, at the foot of the rail. Before a name is
 * set, where to set it. Quit has no button here: its choice still opens from
 * the tray, the app menu and the window's close. The head and the name open Accounts; the
 * rail's Accounts item marks that screen, so this block does not mark it twice. */
export function RailUser({
  account,
  activeKind,
  onOpen,
}: {
  account: AccountSummary;
  activeKind: OperationKind | null;
  onOpen: () => void;
}) {
  const player = defaultPlayer(account);
  const texture = useOwnSkin(player.kind === 'launcher' ? player.name : null);
  const heads = useMicrosoftHeads(player.kind === 'microsoft' ? [player.account] : []);
  const head = player.kind === 'microsoft' ? (heads.get(player.account.profileId) ?? null) : null;
  return (
    <div className={styles.user}>
      <button
        type="button"
        className={styles.userButton}
        title={strings.nav.account}
        onClick={onOpen}
      >
        <SkinHead texture={texture} head={head} size={32} />
        <span className={styles.userText}>
          <span className={styles.userName}>{playerName(player)}</span>
          <span className={styles.userNote}>
            {player.kind === 'none' ? strings.nav.setPlayer : strings.nav.playsByDefault}
          </span>
        </span>
      </button>
      <QuitControl activeKind={activeKind} noButton />
    </div>
  );
}
