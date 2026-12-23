import { Icon } from '../../components/Icon';
import { SkinHead } from '../../components/SkinHead';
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
      <span className={styles.slot}>
        {player.kind === 'microsoft' && <MicrosoftMark size={16} />}
        {player.kind === 'launcher' && <Logo className={styles.launcher} />}
        {player.kind !== 'microsoft' && player.kind !== 'launcher' && (
          <Icon name="account" size={16} className={styles.plain} />
        )}
      </span>
      <span className={styles.name} dir="auto">
        {playerName(player)}
      </span>
      {isDefault && <Icon name="star" size={14} className={styles.star} />}
    </span>
  );
}

/**
 * The chosen player on the launch bar: the skin's head, the name and, for the default, a
 * star after it. A phone shows the head alone: the name and the star stay in the
 * open list, and in `text` for assistive technology.
 */
export function PlayerFace({
  player,
  isDefault,
  texture,
  head,
  headOnly,
}: {
  player: Player;
  isDefault: boolean;
  texture: string | null;
  head: string | null;
  headOnly: boolean;
}) {
  return (
    <span className={styles.face}>
      <SkinHead texture={texture} head={head} size={24} className={styles.head} />
      {!headOnly && (
        <>
          <span className={styles.name} dir="auto">
            {playerName(player)}
          </span>
          {isDefault && <Icon name="star" size={14} className={styles.star} />}
        </>
      )}
    </span>
  );
}
