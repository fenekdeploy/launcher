import styles from './Loading.module.css';

/** When each of the nine cells of the crafting grid lights, in reading order: they go
 * round from the top start corner, then the middle. */
const STEP = [0, 1, 2, 7, 8, 3, 6, 5, 4];

interface LoadingProps {
  /** What is on its way, said under the grid and to assistive technology. */
  label: string;
  /** "area" stands in the middle of the space a screen or panel waits to fill; "inline"
   * is a small grid beside the text, for a row or a list's end. */
  size?: 'area' | 'inline';
  className?: string | undefined;
  /** Shown only: a live region elsewhere already says it. */
  silent?: boolean;
}

/** The crafting grid alone, small, for a button or a line that waits on what it started:
 * the 18 px of an icon, so nothing moves when it comes and goes. */
export function LoadingGrid({
  inButton = true,
  className,
}: {
  inButton?: boolean;
  className?: string | undefined;
}) {
  return (
    <span
      className={[styles.grid, inButton && styles.small, className].filter(Boolean).join(' ')}
      aria-hidden="true"
    >
      {STEP.map((step, cell) => (
        <span
          key={cell}
          className={styles.cell}
          style={{ animationDelay: `${String(step * 90)}ms` }}
        />
      ))}
    </span>
  );
}

/**
 * Something is on its way (concept A): a 3×3 crafting grid whose cells light one after
 * another, and the words for what it waits for. A live status, so it is said once.
 */
export function Loading({ label, size = 'area', className, silent = false }: LoadingProps) {
  const classes = [styles.loading, styles[size], className].filter(Boolean).join(' ');
  return (
    <div className={classes} role={silent ? undefined : 'status'} aria-hidden={silent || undefined}>
      <LoadingGrid inButton={false} />
      <span className={styles.label}>{label}</span>
    </div>
  );
}
