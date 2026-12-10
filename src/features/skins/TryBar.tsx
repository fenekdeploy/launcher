import type { ReactNode } from 'react';
import { MoreMenu } from '../../app/MoreMenu';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon, type IconName } from '../../components/Icon';
import { strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';
import styles from './Skins.module.css';

/** One thing to do with what is tried on, besides wearing it. */
export interface TryAction {
  key: string;
  label: string;
  icon?: IconName | undefined;
  disabled?: boolean | undefined;
  onSelect: () => void;
}

/** A locked item included in a trial, removable directly from the try bar. */
export interface TryLockedItem {
  key: string;
  name: string;
  special?: boolean | undefined;
  onRemove: () => void;
}

interface TryBarProps {
  title: string;
  /** Who made it and its license: a quiet line under the title. */
  credit?: ReactNode;
  /** What trying on means: behind a "?". */
  help: string;
  /** Facts that stay in sight: a full wardrobe, a smaller skin in Minecraft. */
  notes: readonly string[];
  /** Locked cosmetics/trophies in the trial, shown once as removable chips. */
  locked?: readonly TryLockedItem[] | undefined;
  busy: boolean;
  /** True when nothing in the current trial is unlocked to wear. */
  wearDisabled?: boolean | undefined;
  onCancel: () => void;
  onWear: () => void;
  /** "To wardrobe": the one ordinary button beside "Wear". */
  keep?: TryAction | undefined;
  /** The rest, in "⋯". */
  more: readonly TryAction[];
  /** "In Minecraft" and "Wear everywhere", with a Microsoft account. */
  minecraft?: { onWear: () => void; onEverywhere: () => void } | undefined;
  /** A box under the bar, such as the report's reasons. */
  below?: ReactNode;
  sticky?: boolean;
}

/**
 * What is tried on, to wear or not: its name on one line, the
 * explanation behind "?", "Wear" and "To wardrobe" in sight, the rest in "⋯", and a
 * cross to stop trying it on.
 */
export function TryBar({
  title,
  credit,
  help,
  notes,
  locked = [],
  busy,
  wearDisabled = false,
  onCancel,
  onWear,
  keep,
  more: own,
  minecraft,
  below,
  sticky = false,
}: TryBarProps) {
  const w = strings.accounts.skins.wardrobe;
  const d = strings.accounts.skins.decor;
  const m = strings.accounts.skins.minecraft;
  // "Report" stays last, apart from what is done with the skin.
  const more: TryAction[] = [
    ...own.filter((a) => a.key !== 'report'),
    ...(minecraft === undefined
      ? []
      : [
          { key: 'mc', label: m.wear, onSelect: minecraft.onWear },
          { key: 'everywhere', label: m.wearEverywhere, onSelect: minecraft.onEverywhere },
        ]),
    ...own.filter((a) => a.key === 'report'),
  ];
  const action = (a: TryAction, iconOnly: boolean) => (
    <Button
      key={a.key}
      disabled={a.disabled}
      aria-disabled={busy || undefined}
      aria-label={iconOnly ? a.label : undefined}
      title={iconOnly ? a.label : undefined}
      className={iconOnly ? styles.tryIcon : undefined}
      onClick={() => {
        if (!busy) a.onSelect();
      }}
    >
      {a.icon !== undefined && <Icon name={a.icon} size={18} />}
      {!iconOnly && a.label}
    </Button>
  );
  return (
    <section
      className={[styles.tryBar, sticky && styles.tryBarSticky].filter(Boolean).join(' ')}
      aria-label={w.trying.label}
    >
      <div className={styles.tryRow}>
        <div className={styles.tryText}>
          <p className={styles.tryTitle} dir="auto">
            <span>{title}</span>
            <HelpTip label={w.trying.label}>{help}</HelpTip>
          </p>
          {credit}
          {notes.map((note) => (
            <p key={note} className={styles.hint}>
              {note}
            </p>
          ))}
          {locked.length > 0 && (
            <div className={styles.tryLocked}>
              <p className={styles.hint}>
                {d.lockedNote({ name: locked.map((item) => item.name).join(', ') })}
              </p>
              <div className={styles.tryLockedChips}>
                {locked.map((item) => (
                  <span key={item.key} className={styles.tryLockedChip}>
                    <Icon name={item.special === true ? 'verified' : 'star'} size={13} />
                    <span dir="auto">{item.name}</span>
                    <button
                      type="button"
                      className={styles.tryLockedRemove}
                      aria-label={`${w.trying.cancel}: ${item.name}`}
                      title={w.trying.cancel}
                      onClick={item.onRemove}
                    >
                      <Icon name="x" size={12} />
                    </button>
                  </span>
                ))}
              </div>
            </div>
          )}
        </div>
        <div className={styles.tryActions}>
          {more.length > 0 && (
            <MoreMenu
              label={w.trying.more}
              ariaLabel={w.trying.more}
              icon={<Icon name="more" size={18} />}
              caret={false}
              current={false}
              iconOnly
              buttonClassName={styles.tryMenu}
              entries={more.map((a) => ({
                kind: 'item' as const,
                key: a.key,
                label: a.label,
                onSelect: () => {
                  if (!busy && a.disabled !== true) a.onSelect();
                },
              }))}
            />
          )}
          {keep !== undefined && action(keep, onPhone())}
          <Button
            variant="primary"
            disabled={wearDisabled}
            aria-disabled={busy || undefined}
            onClick={() => {
              if (!busy && !wearDisabled) onWear();
            }}
          >
            <Icon name="check" size={18} />
            {w.wear}
          </Button>
        </div>
        <button
          type="button"
          className={styles.tryCancel}
          aria-label={w.trying.cancel}
          title={w.trying.cancel}
          onClick={onCancel}
        >
          <Icon name="x" size={16} />
        </button>
      </div>
      {below}
    </section>
  );
}
