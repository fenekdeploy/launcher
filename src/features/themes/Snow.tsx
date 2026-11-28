import { useMemo } from 'react';
import { drift, noise, systemStill, useSnow } from './winter';
import styles from './Snow.module.css';

/**
 * Snow in winter: from the first of December to the end of February by the
 * computer's clock, pixel drifts lie on the Feed cards and the launch bar, and a few
 * flakes fall at the top of the Feed while animations are on and the system does not
 * ask for reduced motion. Only pictures: nothing here is read out.
 */

/** The drift's outline over its columns, in a box `columns × 4` wide and 16 high. */
function skyline(heights: readonly number[]): { fill: string; edge: string } {
  let edge = '';
  heights.forEach((h, i) => {
    const x = i * 4;
    edge += `${i === 0 ? 'M' : 'L'}${String(x)} ${String(16 - h)}H${String(x + 4)}`;
  });
  const end = heights.length * 4;
  return { fill: `M0 16${edge.replace(/^M/, 'L')}L${String(end)} 16Z`, edge };
}

/** A drift lying on the top edge of what holds it (which is positioned); `full` from
 * end to end, else clear of rounded corners. */
export function Ledge({
  columns,
  seed,
  full = false,
}: {
  columns: number;
  seed: number;
  full?: boolean;
}) {
  const { fill, edge } = useMemo(() => skyline(drift(columns, seed)), [columns, seed]);
  return (
    <svg
      className={[styles.ledge, full && styles.full].filter(Boolean).join(' ')}
      viewBox={`0 0 ${String(columns * 4)} 16`}
      preserveAspectRatio="none"
      aria-hidden="true"
      focusable="false"
    >
      <path className={styles.snow} d={fill} />
      <path className={styles.edge} d={edge} vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

/** A few flakes falling at the top of the page, only while things may move. */
export function Flakes() {
  const { lies, falls } = useSnow();
  // The system's reduced motion is asked here; the setting comes with `falls`.
  if (!lies || !falls || systemStill()) return null;
  return (
    <div className={styles.flakes} aria-hidden="true">
      {Array.from({ length: 22 }, (_, i) => {
        const n = noise(i * 3 + 5);
        return (
          <span
            key={i}
            className={[styles.flake, n < 50 ? styles.small : null].filter(Boolean).join(' ')}
            style={{
              insetInlineStart: `${String((i * 53 + n * 7) % 100)}%`,
              animationDelay: `-${String((n % 40) / 4)}s`,
              animationDuration: `${String(8 + (n % 5))}s`,
            }}
          />
        );
      })}
    </div>
  );
}

/** The drift on the launch bar. */
export function BarSnow() {
  return useSnow().lies ? <Ledge columns={120} seed={3} full /> : null;
}
