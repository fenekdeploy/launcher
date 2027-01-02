import { useSyncExternalStore, type ReactNode } from 'react';
import { reportShown } from '../features/reviews/openReview';
import {
  dismissNotice,
  isNoticeDismissed,
  onDismissedNoticesChange,
} from '../lib/dismissedNotices';
import { ourFailure, reportOf, type ReportTopic } from '../lib/reportable';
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
  /** The error behind `children` that are more than its text, or that a warning says. */
  error?: string | null;
  /** When set, shows a close button that hides this notice permanently on this device. */
  dismissKey?: string;
  /** Runs after the player closes a dismissible notice. */
  onDismiss?: () => void;
}

const icons = { info: 'info', warning: 'warn', danger: 'warn' } as const;

/**
 * A line on a tinted ground with its tone's icon at the inline start (concept A). A
 * notice that shows an error of ours offers "Report the error", with the diagnostic ID
 * of one from the core.
 */
export function Notice({
  tone,
  live = true,
  children,
  actions,
  error = null,
  dismissKey,
  onDismiss,
}: NoticeProps) {
  const dismissed = useSyncExternalStore(
    onDismissedNoticesChange,
    () => dismissKey !== undefined && isNoticeDismissed(dismissKey),
  );
  if (dismissed) return null;

  const role = !live ? undefined : tone === 'danger' ? 'alert' : 'status';
  // A warning mostly says what the player can put right: only a failure of ours counts.
  const said = typeof children === 'string' ? children : null;
  const shown =
    error !== null
      ? reportOf(error)
      : said === null || tone === 'info'
        ? null
        : tone === 'danger'
          ? reportOf(said)
          : ourFailure(said);
  // "Report the error" stands with the notice's own buttons, at the inline end.
  const buttons =
    shown === null ? (
      actions
    ) : (
      <>
        {actions}
        <ReportShown {...shown} />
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
  quiet = false,
  size = 'small',
  ...topic
}: ReportTopic & {
  size?: 'small' | 'normal';
  /** As plain words, beside another button of the kind. */
  quiet?: boolean;
}) {
  return (
    <Button
      variant={quiet ? 'ghost' : 'secondary'}
      size={size}
      onClick={() => {
        reportShown(topic);
      }}
    >
      {strings.reports.reportShown}
    </Button>
  );
}
