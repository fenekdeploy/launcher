import { useEffect, useRef, type ReactNode } from 'react';
import idleDay from '../../crates/setup/art/idle-day.svg';
import idleNight from '../../crates/setup/art/idle-night.svg';
import oopsDay from '../../crates/setup/art/oops-day.svg';
import oopsNight from '../../crates/setup/art/oops-night.svg';
import type { NetworkStatus } from '../lib/contracts';
import { reportOf, type ReportTopic } from '../lib/reportable';
import { isOffline } from '../lib/shownErrors';
import { strings } from '../lib/strings';
import { useReturns } from '../lib/useReturns';
import { Button } from './Button';
import { Icon } from './Icon';
import styles from './LoadFailed.module.css';
import { Notice, ReportShown } from './Notice';
import { PictureCard } from './PictureCard';

/**
 * In place of a screen that failed: Fenek by the block that broke off, what happened and
 * the way on. `whole`: nothing else is on the page, so the card stands in its middle.
 */
export function FailedCard({
  title,
  text,
  detail,
  actions,
  report = null,
  reportButton,
  whole = false,
  alert,
  calm = false,
}: {
  title: string;
  text: string;
  detail?: string | undefined;
  actions: ReactNode;
  /** What the failure is about, when it may be ours; an error from the core adds its ID. */
  report?: ReportTopic | null;
  /** In place of the button that opens the review form, where that cannot help. */
  reportButton?: ReactNode;
  whole?: boolean;
  /** Set by a card that stays while it asks again: false until the next answer is in, so
   * one that fails too is read out anew. */
  alert?: boolean;
  /** Nothing broke, such as a sign-in that ran out: Fenek just waits. */
  calm?: boolean;
}) {
  const topic =
    reportOf(text) ??
    (detail === undefined ? null : reportOf(detail)) ??
    (isOffline() ? null : report);
  const button =
    reportButton ?? (topic === null ? null : <ReportShown {...topic} quiet size="normal" />);
  const card = (
    <PictureCard
      alert={alert === undefined}
      picture={
        <span className={styles.scene}>
          <img
            className={styles.day}
            src={calm ? idleDay : oopsDay}
            width={1117}
            height={937}
            alt=""
          />
          <img
            className={styles.night}
            src={calm ? idleNight : oopsNight}
            width={1117}
            height={937}
            alt=""
          />
        </span>
      }
      title={title}
      text={alert === true ? <span role="alert">{text}</span> : text}
      detail={detail}
      actions={
        <>
          {actions}
          {button !== null && <div className={styles.report}>{button}</div>}
        </>
      }
    />
  );
  return whole ? <div data-whole-failure>{card}</div> : card;
}

/** "Try again" of a failed screen, its main button; while busy it keeps the focus. */
export function RetryButton({
  busy = false,
  onRetry,
  children = strings.loadFailed.retry,
}: {
  busy?: boolean;
  onRetry: () => void;
  children?: ReactNode;
}) {
  return (
    <Button
      variant="primary"
      aria-disabled={busy || undefined}
      onClick={() => {
        if (!busy) onRetry();
      }}
    >
      <Icon name="refresh" size={18} />
      {children}
    </Button>
  );
}

/**
 * In place of a screen that could not load: Fenek by the block that broke off,
 * what happened and "Try again". Without internet it says that playing works without it,
 * and asks again by itself once the connection returns. Over a part that did load it is a
 * strip.
 */
export function LoadFailed({
  network,
  text,
  busy = false,
  asksItself = false,
  strip = false,
  report,
  onRetry,
}: {
  network: NetworkStatus;
  /** What failed, for when there is internet. */
  text: string;
  busy?: boolean;
  /** The screen asks again by itself when the internet returns: this need not. */
  asksItself?: boolean;
  /** What loaded before stays on the screen: a line above it in place of the picture. */
  strip?: boolean;
  /** What to report when it fails with the internet there; null when it is not ours. */
  report: ReportTopic | null;
  onRetry: () => void;
}) {
  const t = strings.loadFailed;
  const returns = useReturns(network);
  const retry = useRef(onRetry);
  useEffect(() => {
    retry.current = onRetry;
  });
  useEffect(() => {
    if (returns > 0 && !asksItself) retry.current();
  }, [returns, asksItself]);
  const offline = network === 'offline';
  if (strip)
    return (
      <Notice
        tone="danger"
        actions={
          <Button size="small" disabled={busy} onClick={onRetry}>
            {t.retry}
          </Button>
        }
      >
        {offline ? t.offlineTitle : text}
      </Notice>
    );
  return (
    <FailedCard
      title={offline ? t.offlineTitle : t.title}
      text={offline ? t.offlineText : text}
      actions={<RetryButton busy={busy} onRetry={onRetry} />}
      report={offline ? null : report}
    />
  );
}
