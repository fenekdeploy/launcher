import { useSyncExternalStore, type ReactNode } from 'react';
import { openReview } from '../features/reviews/openReview';
import {
  dismissNotice,
  isNoticeDismissed,
  onDismissedNoticesChange,
} from '../lib/dismissedNotices';
import { shownError } from '../lib/shownErrors';
import { strings } from '../lib/strings';
import { Button } from './Button';
import { Icon } from './Icon';
import styles from './Notice.module.css';

interface NoticeProps {
  tone: 'info' | 'warning' | 'danger';
  /** False keeps a notice whose text keeps changing (a growing count) out of the live
   * regions, so it is not read out on every change. */
  live?: boolean;
  /** Errors interrupt screen readers; other notices are announced politely. */
  children: ReactNode;
  /** Small buttons at the inline end, the line's text centred on them; they move under
   * the text when the line is narrow. */
  actions?: ReactNode;
  /** When set, shows a close button that hides this notice permanently on this device. */
  dismissKey?: string;
  /** Runs after the player closes a dismissible notice. */
  onDismiss?: () => void;
}

const icons = { info: 'info', warning: 'warn', danger: 'warn' } as const;

/**
 * A line on a tinted ground with its tone's icon at the inline start (concept A). A
 * danger notice that shows an error from the core offers "Report the error" with
 * its diagnostic ID.
 */
export function Notice({
  tone,
  live = true,
  children,
  actions,
  dismissKey,
  onDismiss,
}: NoticeProps) {
  const dismissed = useSyncExternalStore(
    onDismissedNoticesChange,
    () => dismissKey !== undefined && isNoticeDismissed(dismissKey),
  );
  if (dismissed) return null;

  const role = !live ? undefined : tone === 'danger' ? 'alert' : 'status';
  const shown = tone === 'danger' && typeof children === 'string' ? shownError(children) : null;
  // "Report the error" stands with the notice's own buttons, at the inline end.
  const buttons =
    shown === null ? (
      actions
    ) : (
      <>
        {actions}
        <ReportShown
          diagnosticId={shown.diagnosticId}
          category={shown.category}
          subcategory={shown.subcategory}
        />
      </>
    );
  const classes = [styles.notice, styles[tone], buttons !== undefined && styles.withActions]
    .filter(Boolean)
    .join(' ');
  const dismissLabel = dismissKey !== undefined ? strings.notice.dismiss : strings.dialogClose;
  return (
    <div className={classes} role={role}>
      <Icon name={icons[tone]} size={18} className={styles.icon} />
      <div className={styles.text}>{children}</div>
      {buttons !== undefined && <div className={styles.actions}>{buttons}</div>}
      {(dismissKey !== undefined || onDismiss !== undefined) && (
        <button
          type="button"
          className={styles.dismiss}
          aria-label={dismissLabel}
          title={dismissLabel}
          onClick={() => {
            if (dismissKey !== undefined) dismissNotice(dismissKey);
            onDismiss?.();
          }}
        >
          <Icon name="x" size={16} />
        </button>
      )}
    </div>
  );
}

/** "Report the error": the review form, with the error's diagnostic ID and logs. */
export function ReportShown({
  diagnosticId,
  category,
  subcategory = '',
  quiet = false,
}: {
  diagnosticId: string;
  category: string;
  /** '' leaves the form's first subcategory of `category`. */
  subcategory?: string;
  /** As plain words, beside another button of the kind. */
  quiet?: boolean;
}) {
  return (
    <Button
      variant={quiet ? 'ghost' : 'secondary'}
      size="small"
      onClick={() => {
        openReview({
          kind: 'bug',
          category,
          ...(subcategory === '' ? {} : { subcategory }),
          diagnosticId,
          logs: true,
        });
      }}
    >
      {strings.reports.reportShown}
    </Button>
  );
}
