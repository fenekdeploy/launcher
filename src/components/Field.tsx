import { useId, type ReactElement, type ReactNode } from 'react';
import a11y from './a11y.module.css';
import { HelpTip } from './HelpTip';
import styles from './Field.module.css';

interface FieldProps {
  label: string;
  hint?: ReactNode;
  /** "Reset" beside the name, while the value differs from its default. */
  reset?: ReactNode;
  /** Renders the control with the generated id and description wiring. */
  children: (props: { id: string; 'aria-describedby'?: string }) => ReactElement;
}

/** Label, control and optional hint, linked for assistive technology. */
export function Field({ label, hint, reset, children }: FieldProps) {
  const id = useId();
  const hintId = `${id}-hint`;
  const describedBy = hint === undefined ? {} : { 'aria-describedby': hintId };
  // The hint waits behind "?" beside the name; the control is still
  // described by it.
  const tip = hint !== undefined && <HelpTip label={label}>{hint}</HelpTip>;
  return (
    <div className={styles.field}>
      <span className={styles.head}>
        <label htmlFor={id} className={styles.label}>
          {label}
        </label>
        {tip}
        {reset}
      </span>
      {children({ id, ...describedBy })}
      {hint !== undefined && (
        <span id={hintId} className={a11y.visuallyHidden}>
          {hint}
        </span>
      )}
    </div>
  );
}
