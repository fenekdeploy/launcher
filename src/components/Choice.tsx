import { useId, type InputHTMLAttributes, type ReactNode } from 'react';
import a11y from './a11y.module.css';
import { HelpTip } from './HelpTip';
import styles from './Choice.module.css';

type ChoiceProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'title'> & {
  type: 'radio' | 'checkbox';
  /** The choice's name, beside the control. */
  title: ReactNode;
  /** Facts under the title that stay in sight (sizes, counts, what it removes): the
   * control's description. */
  hint?: ReactNode;
  /** What it means, behind "?" after the title: the control is still
   * described by it. */
  tip?: ReactNode;
};

/**
 * A radio or checkbox with a title, an optional "?" and a muted hint under it
 * (concept A): no card around it, the control in the accent color.
 */
export function Choice({ type, title, hint, tip, ...input }: ChoiceProps) {
  const hintId = useId();
  const tipId = useId();
  const describedBy = [hint === undefined ? '' : hintId, tip === undefined ? '' : tipId]
    .join(' ')
    .trim();
  return (
    <div className={styles.choice}>
      <span className={styles.head}>
        <label className={styles.label}>
          <input
            type={type}
            aria-describedby={describedBy === '' ? undefined : describedBy}
            {...input}
          />
          <span>{title}</span>
        </label>
        {tip !== undefined && (
          <HelpTip label={typeof title === 'string' ? title : undefined}>{tip}</HelpTip>
        )}
      </span>
      {tip !== undefined && (
        <span id={tipId} className={a11y.visuallyHidden}>
          {tip}
        </span>
      )}
      {hint !== undefined && (
        <span id={hintId} className={styles.hint}>
          {hint}
        </span>
      )}
    </div>
  );
}
