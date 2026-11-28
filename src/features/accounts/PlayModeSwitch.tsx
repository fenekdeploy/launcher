import { Segmented } from '../../components/Segmented';
import { strings } from '../../lib/strings';
import styles from './Accounts.module.css';
import { playModeHint } from './players';

const a = strings.accounts;

export function PlayModeSwitch({
  label,
  offline,
  allowed,
  disabled,
  pending = false,
  fill = true,
  onChange,
}: {
  /** The group's name for assistive technology. */
  label: string;
  offline: boolean;
  allowed: boolean;
  /** The settings cannot be written. */
  disabled: boolean;
  /** A change is being saved: the radios wait, but keep the focus. */
  pending?: boolean;
  /** As wide as its card (the default), or only as wide as its words. */
  fill?: boolean;
  onChange: (offline: boolean) => void;
}) {
  return (
    <Segmented
      label={label}
      fill={fill}
      options={[
        { value: true, label: a.modeOffline, disabled: !allowed },
        { value: false, label: a.modeDemo },
      ]}
      value={offline && allowed}
      disabled={disabled}
      pending={pending}
      onChange={onChange}
    />
  );
}

/**
 * What the chosen mode means. The other mode's words hold their room too, unseen, so
 * the card keeps its height when the mode changes.
 */
export function PlayModeHint({ offline, allowed }: { offline: boolean; allowed: boolean }) {
  const other = allowed ? playModeHint(!offline, true) : null;
  return (
    <p className={[styles.hint, styles.modeHints].join(' ')}>
      <span>{playModeHint(offline, allowed)}</span>
      {other !== null && (
        <span className={styles.modeHintRoom} aria-hidden="true">
          {other}
        </span>
      )}
    </p>
  );
}
