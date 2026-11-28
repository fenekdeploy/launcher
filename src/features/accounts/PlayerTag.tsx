import { Icon } from '../../components/Icon';
import { Logo } from '../../components/Logo';
import { MicrosoftMark } from '../../components/MicrosoftMark';
import styles from './PlayerTag.module.css';
import { type Player, playerName } from './players';

/**
 * A player as a list shows it: a star when it is the default, Microsoft's mark for a
 * Microsoft account, the launcher's for the launcher account, then the name. The marks
 * are pictures only: `playerText` says the same in words.
 */
export function PlayerTag({ player, isDefault = false }: { player: Player; isDefault?: boolean }) {
  return (
    <span className={styles.tag}>
      {isDefault && <Icon name="star" size={14} className={styles.star} />}
      {player.kind === 'microsoft' && <MicrosoftMark />}
      {player.kind === 'launcher' && <Logo className={styles.launcher} />}
      <span className={styles.name} dir="auto">
        {playerName(player)}
      </span>
    </span>
  );
}
