import { MoreMenu, type MenuItem } from '../../../app/MoreMenu';
import { Button } from '../../../components/Button';
import { Icon } from '../../../components/Icon';
import type { SaveSummary, SaveSync } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { saveLine, syncText } from './saveLine';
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

/** Where a world stands with the cloud, as a small mark after its name: the line under
 * it says the same in words, but a narrow row cuts the line before its end. */
const SYNC_MARK = {
  cloud: 'cloud',
  sending: 'refresh',
  waiting: 'clock',
  hereOnly: 'pin',
  copy: 'copies',
  openElsewhere: 'warn',
} as const satisfies Record<SaveSync['state'], string>;

/**
 * One world on the installation page: its icon, its name (which opens its
 * details), «mode · played · when», "Play" straight into it where the game can,
 * and the rest in «…».
 */
export function SaveRow({
  world,
  sync,
  quickPlay,
  disabled,
  onInfo,
  onPlay,
  entries,
}: {
  world: SaveSummary;
  /** Where it stands with the player's cloud, while its worlds sync. */
  sync: SaveSync | null;
  /** The game opens a world at once (1.20 and later): "Play" is offered. */
  quickPlay: boolean;
  /** Something runs: "Play" and the menu wait. */
  disabled: boolean;
  onInfo: () => void;
  onPlay: () => void;
  entries: readonly MenuItem[];
}) {
  const line = saveLine(world, sync);
  return (
    <li className={styles.row}>
      <SaveIcon icon={world.icon} />
      <button type="button" className={styles.text} onClick={onInfo}>
        <span className={styles.nameRow}>
          <span className={styles.name} dir="auto">
            {world.name}
          </span>
          {sync !== null && (
            <span
              className={[styles.syncMark, styles[sync.state]].join(' ')}
              title={syncText(sync) ?? undefined}
            >
              <Icon name={SYNC_MARK[sync.state]} size={14} />
            </span>
          )}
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
