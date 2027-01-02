import type { ReactNode } from 'react';
import { reportShown } from '../features/reviews/openReview';
import { reportOf } from '../lib/reportable';
import { shownError } from '../lib/shownErrors';
import { strings } from '../lib/strings';
import styles from './ErrorLine.module.css';

/**
 * A failure in one line under what failed, where a notice does not fit. When the failure
 * is ours, "Report this error" follows it in the same line, as in a danger notice.
 */
export function ErrorLine({
  id,
  className,
  children,
}: {
  id?: string;
  className?: string | undefined;
  children: ReactNode;
}) {
  const topic = typeof children === 'string' ? reportOf(children) : null;
  // A field's own refusal says what to type; there is nothing to report.
  const typed = typeof children === 'string' && shownError(children)?.code === 'INVALID_INPUT';
  return (
    <p id={id} className={className} role="alert">
      {children}
      {topic !== null && !typed && (
        <>
          {' '}
          <button
            type="button"
            className={styles.report}
            onClick={() => {
              reportShown(topic);
            }}
          >
            {strings.reports.reportShown}
          </button>
        </>
      )}
    </p>
  );
}
