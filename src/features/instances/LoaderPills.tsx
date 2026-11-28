import { useId } from 'react';
import type { LoaderKind } from '../../lib/contracts';
import { HelpTip } from '../../components/HelpTip';
import a11y from '../../components/a11y.module.css';
import { strings } from '../../lib/strings';
import styles from './LoaderPills.module.css';

const tl = strings.loaders;

/** The pills when the page does not say: every loader of the game's newer versions. */
const OPTIONS: readonly (LoaderKind | 'none')[] = [
  'none',
  'fabric',
  'quilt',
  'forge',
  'neoforge',
  'optifine',
];

interface LoaderPillsProps {
  value: LoaderKind | 'none';
  /** The loaders this game version has builds of, in their order (`loadersFor`). */
  options?: readonly (LoaderKind | 'none')[];
  onChange: (kind: LoaderKind | 'none') => void;
  /** Said in the hint's place when the chosen loader cannot be had (no version for the
   * game's), so the form keeps its height. */
  note?: string | null;
}

/**
 * The mod loader as a row of pills: native radio buttons in a named group,
 * so the keyboard moves between them with the arrow keys and the group is one tab
 * stop. The chosen loader's hint describes the group and waits behind "?".
 */
export function LoaderPills({ value, options = OPTIONS, onChange, note = null }: LoaderPillsProps) {
  const name = useId();
  const hintId = `${name}-hint`;
  return (
    <fieldset className={styles.group} aria-describedby={hintId}>
      <legend className={styles.legend}>
        {tl.loader}
        {/* What the chosen loader is waits behind "?"; a reason it cannot be had stays. */}
        <HelpTip label={value === 'none' ? tl.noneShort : tl.names[value]}>
          {tl.hints[value]}
        </HelpTip>
      </legend>
      <div className={styles.pills}>
        {options.map((kind) => (
          <label key={kind} className={styles.pill}>
            <input
              type="radio"
              className={styles.input}
              name={name}
              value={kind}
              checked={value === kind}
              onChange={() => {
                onChange(kind);
              }}
            />
            <span className={styles.face}>{kind === 'none' ? tl.noneShort : tl.names[kind]}</span>
          </label>
        ))}
      </div>
      <p
        id={hintId}
        className={note !== null ? [styles.hint, styles.note].join(' ') : a11y.visuallyHidden}
      >
        {note ?? tl.hints[value]}
      </p>
    </fieldset>
  );
}
