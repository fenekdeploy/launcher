import { useEffect, useRef } from 'react';
import oopsDay from '../../crates/setup/art/oops-day.svg';
import oopsNight from '../../crates/setup/art/oops-night.svg';
import type { NetworkStatus } from '../lib/contracts';
import { strings } from '../lib/strings';
import { useReturns } from '../lib/useReturns';
import { Button } from './Button';
import { Icon } from './Icon';
import styles from './LoadFailed.module.css';
import { Notice } from './Notice';
import { PictureCard } from './PictureCard';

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
    <PictureCard
      alert
      picture={
        <span className={styles.scene}>
          <img className={styles.day} src={oopsDay} width={1117} height={937} alt="" />
          <img className={styles.night} src={oopsNight} width={1117} height={937} alt="" />
        </span>
      }
      title={offline ? t.offlineTitle : t.title}
      text={offline ? t.offlineText : text}
      actions={
        <Button variant="primary" disabled={busy} onClick={onRetry}>
          <Icon name="refresh" size={18} />
          {t.retry}
        </Button>
      }
    />
  );
}
