import type { CSSProperties } from 'react';
import forms from '../../../components/forms.module.css';
import type { MemoryPolicy } from '../../../lib/contracts';
import { toInt } from '../../../lib/format';
import { heapLabel } from './heapLabel';
import { HEAP_STEP, scaleEnd } from './heapScale';
import styles from './InstanceSettings.module.css';

/** The most numbers under the scale. */
const TICKS = 5;

/**
 * Whole gibibytes along the scale, at most TICKS of them, both ends included; the two ends
 * themselves on a weak device whose scale has no whole gibibyte, none for one amount alone.
 */
function ticks(min: number, max: number): number[] {
  const first = Math.ceil(min / 1024);
  const last = Math.floor(max / 1024);
  if (last < first) return min === max ? [] : [min / 1024, max / 1024];
  if (last === first) return [first];
  const every = Math.max(1, Math.ceil((last - first) / (TICKS - 1)));
  const found: number[] = [];
  for (let gib = first; gib < last; gib += every) found.push(gib);
  // The last number is always the scale's end; one too close to it gives way.
  if (found.length > 1 && last - (found.at(-1) ?? 0) < every / 2) found.pop();
  return [...found, last];
}

/**
 * The installation's memory as a scale (variant 1): whole gibibytes under it,
 * the launcher's advice as a mark on it. Without the computer's limits it is a field.
 */
export function MemorySlider({
  id,
  value,
  policy,
  recommendedMib,
  disabled,
  describedBy,
  onChange,
}: {
  id: string;
  value: string;
  policy: MemoryPolicy | null;
  recommendedMib: number | null;
  disabled: boolean;
  describedBy: string;
  onChange: (value: string) => void;
}) {
  if (policy === null) {
    return (
      <input
        id={id}
        className={[forms.input, styles.narrow].join(' ')}
        type="number"
        inputMode="numeric"
        step={HEAP_STEP}
        value={value}
        disabled={disabled}
        aria-describedby={describedBy}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    );
  }
  const min = policy.minHeapMib;
  // Never past what the policy allows: a weak computer or phone may allow little more
  // than the minimum, and a larger amount would only be refused on save.
  const max = Math.max(policy.maxHeapMib, min);
  const mib = toInt(value);
  const shown = Number.isNaN(mib) ? min : Math.min(Math.max(mib, min), max);
  const end = scaleEnd(min, max);
  const at = (amount: number): CSSProperties =>
    ({
      '--at': String(amount <= min ? 0 : amount >= max ? 1 : (amount - min) / (end - min)),
    }) as CSSProperties;
  return (
    <div className={styles.scale}>
      <input
        id={id}
        type="range"
        className={styles.range}
        min={min}
        max={end}
        step={HEAP_STEP}
        value={shown === max ? end : shown}
        disabled={disabled}
        aria-valuetext={heapLabel(shown)}
        aria-describedby={describedBy}
        onChange={(event) => {
          onChange(String(Math.min(Number(event.target.value), max)));
        }}
      />
      {recommendedMib !== null && recommendedMib >= min && recommendedMib <= max && (
        <span className={styles.mark} style={at(recommendedMib)} aria-hidden="true" />
      )}
      <span className={styles.ticks} aria-hidden="true">
        {ticks(min, max).map((gib, i, all) => (
          <span key={gib} className={styles.tick} style={at(gib * 1024)}>
            {/* The ends say the unit; the numbers between them do not need it. */}
            {i === 0 || i === all.length - 1 ? heapLabel(gib * 1024) : gib}
          </span>
        ))}
      </span>
    </div>
  );
}
