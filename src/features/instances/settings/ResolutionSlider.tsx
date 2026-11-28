import type { CSSProperties } from 'react';
import { strings } from '../../../lib/strings';
import styles from './InstanceSettings.module.css';
import { LEAST_PERCENT, PERCENT_STEP, WHOLE_PERCENT } from './phoneFrame';

const t = strings.instanceSettings;
const TICKS = [LEAST_PERCENT, 75, WHOLE_PERCENT];

/**
 * The game's resolution on a phone as a scale, like the memory's: 50 to 100 % in
 * steps of 5, the launcher's pick for this phone as a mark on it.
 */
export function ResolutionSlider({
  id,
  value,
  advice,
  disabled,
  describedBy,
  onChange,
}: {
  id: string;
  value: number;
  advice: number;
  disabled: boolean;
  describedBy: string;
  onChange: (value: number) => void;
}) {
  const at = (percent: number): CSSProperties =>
    ({
      '--at': String((percent - LEAST_PERCENT) / (WHOLE_PERCENT - LEAST_PERCENT)),
    }) as CSSProperties;
  const shown = Math.min(Math.max(value, LEAST_PERCENT), WHOLE_PERCENT);
  return (
    <div className={styles.scale}>
      <input
        id={id}
        type="range"
        className={styles.range}
        min={LEAST_PERCENT}
        max={WHOLE_PERCENT}
        step={PERCENT_STEP}
        value={shown}
        disabled={disabled}
        aria-valuetext={t.phoneResolutionPercent({ percent: shown })}
        aria-describedby={describedBy}
        onChange={(event) => {
          onChange(Number(event.target.value));
        }}
      />
      {advice >= LEAST_PERCENT && advice <= WHOLE_PERCENT && (
        <span className={styles.mark} style={at(advice)} aria-hidden="true" />
      )}
      <span className={styles.ticks} aria-hidden="true">
        {TICKS.map((percent, i) => (
          <span key={percent} className={styles.tick} style={at(percent)}>
            {/* The ends say the unit; the number between them does not need it. */}
            {i === 0 || i === TICKS.length - 1 ? t.phoneResolutionPercent({ percent }) : percent}
          </span>
        ))}
      </span>
    </div>
  );
}
