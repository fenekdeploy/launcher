import styles from './Loading.module.css';

/** When each of the nine cells of the crafting grid lights, in reading order: they go
 * round from the top start corner, then the middle. */
const STEP = [0, 1, 2, 7, 8, 3, 6, 5, 4];

const CELLS = STEP.length;
/** How bright a cell is by how long ago the light was there: as in the animation. */
const LIT = [1, 0.6, 0.2];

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
  turn,
}: {
  inButton?: boolean;
  className?: string | undefined;
  /** Moves the light one cell for each number and never by itself: an animation draws the
   * screen 60 times a second, too much where a phone shows it for minutes. */
  turn?: number | undefined;
}) {
  return (
    <span
      className={[
        styles.grid,
        inButton && styles.small,
        turn !== undefined && styles.still,
        className,
      ]
        .filter(Boolean)
        .join(' ')}
      aria-hidden="true"
    >
      {STEP.map((step, cell) => (
        <span
          key={cell}
          className={styles.cell}
          style={
            turn === undefined
              ? { animationDelay: `${String(step * 90)}ms` }
              : { ['--lit' as string]: LIT[(turn + CELLS - step) % CELLS] ?? 0 }
          }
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
