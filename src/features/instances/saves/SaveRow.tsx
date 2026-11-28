import { MoreMenu, type MenuItem } from '../../../app/MoreMenu';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import type { SaveSummary } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { saveLine } from './saveLine';
import styles from './Saves.module.css';

const t = strings.details.saves;

/** A world's icon, or a quiet globe when it has none. */
export function SaveIcon({ icon, large = false }: { icon: string | null; large?: boolean }) {
  const className = large ? styles.iconLarge : styles.icon;
  return icon === null ? (
    <span className={[className, styles.iconNone].join(' ')} aria-hidden="true">
      <Icon name="worlds" size={large ? 32 : 20} />
    </span>
  ) : (
    <img className={className} src={icon} alt="" draggable={false} />
  );
}

/**
 * One world on the installation page: its icon, its name (which opens its
 * details), «mode · played · when», "Play" straight into it where the game can,
 * and the rest in «…».
 */
export function SaveRow({
  world,
  quickPlay,
  disabled,
  onInfo,
  onPlay,
  entries,
}: {
  world: SaveSummary;
  /** The game opens a world at once (1.20 and later): "Play" is offered. */
  quickPlay: boolean;
  /** Something runs: "Play" and the menu wait. */
  disabled: boolean;
  onInfo: () => void;
  onPlay: () => void;
  entries: readonly MenuItem[];
}) {
  const line = saveLine(world);
  return (
    <li className={styles.row}>
      <SaveIcon icon={world.icon} />
      <button type="button" className={styles.text} onClick={onInfo}>
        <span className={styles.name} dir="auto">
          {world.name}
        </span>
        {line !== '' && <span className={styles.line}>{line}</span>}
      </button>
      {quickPlay && (
        <Button
          size="small"
          className={styles.play}
          aria-label={t.playIn({ name: world.name })}
          title={disabled ? t.busy : undefined}
          aria-disabled={disabled || undefined}
          onClick={() => {
            if (!disabled) onPlay();
          }}
        >
          <Icon name="play" size={16} />
          <span className={styles.playWord}>{t.play}</span>
        </Button>
      )}
      <MoreMenu
        label={t.more({ name: world.name })}
        ariaLabel={t.more({ name: world.name })}
        icon={<Icon name="more" size={18} />}
        caret={false}
        current={false}
        buttonClassName={styles.more}
        menuClassName={styles.menu}
        entries={entries}
      />
    </li>
  );
}
