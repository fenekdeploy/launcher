import { useMemo } from 'react';
import { foldLogLines, gameLineLevel } from '../lib/logLines';
import styles from './LogLines.module.css';

interface LogLinesProps {
  lines: readonly string[];
  className?: string | undefined;
  label?: string | undefined;
  focusable?: boolean | undefined;
}

/**
 * Renders game log lines with the same log4j folding and severity highlighting
 * as the live Console window. Keeps a `<pre dir="ltr">` root for plain-text
 * semantics and keyboard scrolling.
 */
export function LogLines({ lines, className, label, focusable = false }: LogLinesProps) {
  const entries = useMemo(
    () => foldLogLines(lines).map((text) => ({ text, level: gameLineLevel(text) })),
    [lines],
  );
  const classes = [styles.output, className].filter(Boolean).join(' ');

  return (
    <pre
      className={classes}
      dir="ltr"
      tabIndex={focusable ? 0 : undefined}
      role={label !== undefined ? 'region' : undefined}
      aria-label={label}
    >
      {entries.map((entry, index) => (
        <span key={index} className={styles.line} data-level={entry.level}>
          {entry.text}
        </span>
      ))}
    </pre>
  );
}
