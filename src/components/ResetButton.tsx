import type { ReactNode } from 'react';
import { Icon } from './Icon';
import { Tag } from './Tag';
import { strings } from '../lib/strings';
import styles from './ResetButton.module.css';

interface ResetButtonProps {
  /** The value it puts back, as the player reads it: its name says it ("Reset: 4096"). */
  value: string;
  /** The setting cannot be changed now (it cannot be written, the installation is busy). */
  disabled?: boolean | undefined;
  /** A change is being saved: presses wait, but the focus stays. */
  pending?: boolean | undefined;
  onReset: () => void;
}

/** What the player chooses or types, nearest to the arrow: the chosen one of a group. */
const CONTROLS = [
  'input:checked',
  '[role="radio"][aria-checked="true"]',
  'select',
  'textarea',
  'input:not([type="radio"]):not([type="checkbox"]):not([type="hidden"])',
].join(', ');

function settingOf(button: HTMLElement): HTMLElement | null {
  for (let around = button.parentElement; around !== null; around = around.parentElement) {
    const found = [...around.querySelectorAll<HTMLElement>(CONTROLS)].find(
      (control) => control !== button && !control.matches(':disabled'),
    );
    if (found !== undefined) return found;
  }
  return null;
}

/**
 * "Reset" beside a setting that differs from its default: a small arrow whose
 * name and tooltip say the value it puts back. Shown only while there is something to
 * put back.
 */
export function ResetButton({ value, disabled, pending, onReset }: ResetButtonProps) {
  const label = strings.unsaved.reset({ value });
  return (
    <button
      type="button"
      className={styles.reset}
      aria-label={label}
      title={label}
      disabled={disabled}
      aria-disabled={pending || undefined}
      onClick={(event) => {
        if (pending) return;
        // The arrow goes with the value it put back: the focus goes to the setting.
        const control = settingOf(event.currentTarget);
        onReset();
        control?.focus();
      }}
    >
      <Icon name="undo" size={16} mirror />
    </button>
  );
}

/**
 * A group's name with "Reset" beside it, in place of a legend (a button inside a
 * legend would join the group's name): the fieldset takes its name from `id`.
 */
export function GroupHead({ id, label, reset }: { id: string; label: string; reset?: ReactNode }) {
  return (
    <span className={styles.labelled}>
      <span id={id} className={styles.legend}>
        {label}
      </span>
      {reset}
    </span>
  );
}

/**
 * "Shared" beside a setting's name where "Reset" would be: the value follows
 * the shared settings. One line, as wide as its word.
 */
export function SharedTag() {
  return (
    <span className={styles.shared}>
      <Tag tone="neutral">{strings.sharedSettings.tag}</Tag>
    </span>
  );
}
