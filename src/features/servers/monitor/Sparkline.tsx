import type { MonitorHour } from '../../../lib/contracts';
import { strings } from '../../../lib/strings';
import { sparkline } from './monitor';
import styles from './Monitor.module.css';

const m = strings.monitor;

/** Players online over the last day as a thin line; hours the server did not answer
 * leave a gap. Time runs in the reading direction. */
export function Sparkline({
  hours,
  week = false,
  period,
}: {
  hours: readonly MonitorHour[];
  /** The hours are a week's, not a day's. */
  week?: boolean;
  /** Explicit range label: day, week, or month (30 days). */
  period?: 'day' | 'week' | 'month';
}) {
  const { points, min, max } = sparkline(hours);
  const runs: string[] = [];
  let run = '';
  for (const point of points) {
    if (point === null) {
      if (run !== '') runs.push(run);
      run = '';
      continue;
    }
    const at = `${(point.x * 100).toFixed(2)} ${(22 - point.y * 20).toFixed(2)}`;
    run += run === '' ? `M${at}` : ` L${at}`;
  }
  if (run !== '') runs.push(run);
  const range = period ?? (week ? 'week' : 'day');
  const label =
    range === 'month'
      ? max === 0
        ? m.mine.monthEmpty
        : m.mine.monthRange({ min, max })
      : range === 'week'
        ? max === 0
          ? m.mine.weekEmpty
          : m.mine.weekRange({ min, max })
        : max === 0
          ? m.dayEmpty
          : m.day({ min, max });
  return (
    <figure className={styles.spark}>
      <svg
        className={styles.sparkLine}
        viewBox="0 0 100 24"
        preserveAspectRatio="none"
        role="img"
        aria-label={label}
      >
        {runs.map((path) => (
          <path key={path} d={path} vectorEffect="non-scaling-stroke" />
        ))}
      </svg>
      <figcaption className={styles.sparkLabel}>{label}</figcaption>
    </figure>
  );
}
