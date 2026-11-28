import styles from './ProgressBar.module.css';

interface ProgressBarProps {
  /** How far, out of max; null while it is not known (a run of lit blocks goes along the bar). */
  value: number | null;
  max?: number | undefined;
  /** The bar's name for assistive technology. */
  label: string;
  className?: string | undefined;
}

/** Concept A's progress bar: a row of blocks that light one after another. */
export function ProgressBar({ value, max = 100, label, className }: ProgressBarProps) {
  const shown = value === null || !Number.isFinite(value) ? undefined : Math.max(0, value);
  return (
    <progress
      className={[styles.bar, className].filter(Boolean).join(' ')}
      value={shown}
      max={max > 0 ? max : 100}
      aria-label={label}
    />
  );
}
