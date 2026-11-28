import { useId, type ReactNode, type Ref } from 'react';
import a11y from './a11y.module.css';
import { HelpTip } from './HelpTip';
import styles from './Switch.module.css';

interface SwitchProps {
  /** What it turns on, shown beside it: its accessible name. */
  label: ReactNode;
  /** More about it, under it: its accessible description. */
  hint?: ReactNode;
  checked: boolean;
  /** It cannot be changed (the setting cannot be written). */
  disabled?: boolean;
  /** A change is being saved: presses wait, but the focus stays (a disabled control
   * loses it in WebView2 and WebKit). */
  pending?: boolean;
  className?: string | undefined;
  /** The checkbox itself, for handing the focus back to it. */
  inputRef?: Ref<HTMLInputElement> | undefined;
  onChange: (on: boolean) => void;
}

/**
 * An on/off setting that applies at once (concept A): a native checkbox with the role
 * of a switch, drawn as a track with a knob that moves to the inline end when on.
 */
export function Switch({
  label,
  hint,
  checked,
  disabled = false,
  pending = false,
  className,
  inputRef,
  onChange,
}: SwitchProps) {
  const hintId = useId();
  const control = (
    <label className={[styles.switch, className].filter(Boolean).join(' ')}>
      <input
        ref={inputRef}
        type="checkbox"
        role="switch"
        checked={checked}
        disabled={disabled}
        aria-disabled={pending || undefined}
        aria-describedby={hint === undefined ? undefined : hintId}
        onChange={(event) => {
          if (!pending) onChange(event.target.checked);
        }}
      />
      <span>{label}</span>
    </label>
  );
  if (hint === undefined) return control;
  // The hint waits behind "?" after the switch.
  return (
    <div className={styles.field}>
      {control}
      <HelpTip label={typeof label === 'string' ? label : undefined}>{hint}</HelpTip>
      <span id={hintId} className={a11y.visuallyHidden}>
        {hint}
      </span>
    </div>
  );
}
