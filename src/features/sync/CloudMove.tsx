import type { ReactNode } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Icon, type IconName } from '../../components/Icon';
import { ProgressBar } from '../../components/ProgressBar';
import { formatBytes } from '../../lib/format';
import type { SyncCloudProvider } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { CloudMark } from './CloudMark';
import { speedText, unbroken } from './cloudName';
import styles from './CloudMove.module.css';

const t = strings.sync;

/** Where a move of the worlds between clouds stands. */
export type CloudMoveStage =
  | { stage: 'ask' }
  | { stage: 'signIn' }
  | { stage: 'moving'; done: number; count: number; name: string; bytes: number; total: number }
  | { stage: 'done' };

/** One cloud in the picture: its mark, its name and what it holds. */
function CloudCard({
  provider,
  name,
  line,
  to,
  done,
}: {
  provider: SyncCloudProvider;
  name: string;
  line: string;
  to: boolean;
  done: boolean;
}) {
  return (
    <div className={[styles.cloud, to && styles.to].filter(Boolean).join(' ')}>
      <span className={styles.mark}>
        <CloudMark provider={provider} size={30} />
        {done && (
          <span className={styles.badge}>
            <Icon name="check" size={14} />
          </span>
        )}
      </span>
      <strong className={styles.cloudName}>{name}</strong>
      <span className={styles.cloudLine}>{line}</span>
    </div>
  );
}

/** One step under the picture, lit as the move gets to it. */
export function Step({
  icon,
  state,
  children,
}: {
  icon: IconName;
  state: 'todo' | 'now' | 'done';
  children: ReactNode;
}) {
  return (
    <li className={[styles.step, styles[state]].join(' ')}>
      <span className={styles.stepMark} aria-hidden="true">
        {state === 'done' ? <Icon name="check" size={16} /> : <Icon name={icon} size={16} />}
      </span>
      <span className={styles.stepText}>{children}</span>
    </li>
  );
}

/**
 * Settings → Sync: the worlds move from the cloud they are in to the one chosen here
 * The picture shows both clouds and the worlds between them; the steps under
 * it light up as the launcher signs in to the old cloud, carries the worlds over and
 * the other devices follow.
 */
export function CloudMove({
  from,
  to,
  fromCloud,
  toCloud,
  count,
  bytes,
  at,
  rate,
  onMove,
  onReopen,
  onClose,
}: {
  from: string;
  to: string;
  fromCloud: SyncCloudProvider;
  toCloud: SyncCloudProvider;
  count: number;
  bytes: number;
  at: CloudMoveStage;
  /** Bytes a second while the worlds go, once known. */
  rate: number | null;
  onMove: () => void;
  /** Opens the old cloud's sign-in page again. */
  onReopen: () => void;
  /** Cancel while it signs in, hide while worlds go, close otherwise. */
  onClose: () => void;
}) {
  // "4 worlds · 1.4 GiB" breaks only between its parts in a narrow card.
  const size = t
    .moveFacts({ count, size: formatBytes(bytes) })
    .split(' · ')
    .map((part) => part.replace(/ /g, '\u00a0'))
    .join(' · ');
  const order = ['ask', 'signIn', 'moving', 'done'] as const;
  const reached = order.indexOf(at.stage);
  const stateOf = (step: 1 | 2 | 3): 'todo' | 'now' | 'done' => {
    if (at.stage === 'ask') return 'todo';
    if (reached > step) return 'done';
    return reached === step ? 'now' : 'todo';
  };
  const title =
    at.stage === 'ask'
      ? t.moveTitle({ cloud: to })
      : at.stage === 'signIn'
        ? t.moveWaitTitle({ from })
        : at.stage === 'moving'
          ? t.moveRunningTitle
          : t.moveDoneTitle;
  const running = at.stage === 'signIn' || at.stage === 'moving';
  return (
    <Dialog title={title} onClose={onClose}>
      <div className={styles.scene} aria-hidden="true">
        <CloudCard provider={fromCloud} name={from} line={size} to={false} done={false} />
        <div className={styles.path}>
          <span className={styles.worlds}>
            {[0, 1, 2].map((i) => (
              <span key={i} className={styles.world}>
                <Icon name="worlds" size={16} />
              </span>
            ))}
          </span>
          <span className={[styles.track, running && styles.going].filter(Boolean).join(' ')}>
            <span className={styles.line} />
            <Icon name="next" size={18} mirror />
          </span>
        </div>
        <CloudCard
          provider={toCloud}
          name={to}
          line={
            at.stage === 'done'
              ? size
              : at.stage === 'moving'
                ? t.moveCount({ done: at.done, count: at.count })
                : t.moveEmpty
          }
          to
          done={at.stage === 'done'}
        />
      </div>
      {at.stage === 'done' ? (
        <p className={styles.lead}>{t.moveDone({ count, cloud: to })}</p>
      ) : (
        <ol className={styles.steps}>
          <Step icon="key" state={stateOf(1)}>
            {t.moveSignIn({ from })}
            {at.stage === 'signIn' && <span className={styles.stepNote}>{t.moveWait}</span>}
          </Step>
          <Step icon="upload" state={stateOf(2)}>
            {t.moveWorlds({ cloud: to })}
            {at.stage === 'moving' && (
              <span className={styles.stepProgress}>
                <ProgressBar
                  value={at.bytes}
                  max={Math.max(at.total, 1)}
                  label={t.moveRunningTitle}
                />
                <span className={[styles.stepNote, styles.numbers].join(' ')}>
                  <bdi>{at.name}</bdi>
                  {' · '}
                  {t.moveCount({ done: unbroken(at.bytes), count: unbroken(at.total) })}
                  {rate !== null && ` · ${speedText(rate)}`}
                </span>
              </span>
            )}
          </Step>
          <Step icon="computer" state={stateOf(3)}>
            {t.moveDevices({ cloud: to })}
          </Step>
        </ol>
      )}
      {at.stage !== 'done' && <p className={styles.keeps}>{t.moveKeeps({ from })}</p>}
      <div className={dialog.actions}>
        {at.stage === 'ask' && (
          <>
            <Button variant="primary" size="small" onClick={onMove}>
              <Icon name="cloud" size={16} />
              {t.move}
            </Button>
            <Button size="small" onClick={onClose}>
              {t.cancel}
            </Button>
          </>
        )}
        {at.stage === 'signIn' && (
          <>
            <Button size="small" onClick={onReopen}>
              <Icon name="link" size={16} />
              {t.reopen}
            </Button>
            <Button size="small" onClick={onClose}>
              {t.cancel}
            </Button>
          </>
        )}
        {at.stage === 'moving' && (
          <Button size="small" onClick={onClose}>
            {t.moveHide}
          </Button>
        )}
        {at.stage === 'done' && (
          <Button variant="primary" size="small" onClick={onClose}>
            {t.moveClose}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
