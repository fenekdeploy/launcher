import type { ReactNode } from 'react';
import type { LabelColor } from '../lib/contracts';
import styles from './LabelTag.module.css';

const TONES: Record<LabelColor, string | undefined> = {
  green: styles.green,
  blue: styles.blue,
  yellow: styles.yellow,
  red: styles.red,
  grey: styles.grey,
  violet: styles.violet,
};

/**
 * An installation's label: its name in one of six tones. The name is the
 * player's text, shown as text and isolated so it never turns the line around it.
 */
export function LabelTag({
  name,
  color,
  children,
  className,
}: {
  name: string;
  color: LabelColor;
  /** What follows the name inside the pill (a remove button). */
  children?: ReactNode;
  className?: string | undefined;
}) {
  return (
    <span
      className={[styles.tag, TONES[color] ?? styles.grey, className].filter(Boolean).join(' ')}
    >
      <bdi className={styles.name} dir="auto">
        {name}
      </bdi>
      {children}
    </span>
  );
}

/** «+2»: labels that did not fit. */
export function MoreTag({ count, label }: { count: number; label: string }) {
  return (
    <span className={[styles.tag, styles.more].join(' ')} aria-label={label} title={label}>
      <bdi dir="ltr">{`+${String(count)}`}</bdi>
    </span>
  );
}
