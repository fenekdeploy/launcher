import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Fact, Facts } from '../../components/Facts';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Tag } from '../../components/Tag';
import a11y from '../../components/a11y.module.css';
import type { SyncCloudProvider, SyncConnectProblem, SyncView } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc, onSyncMove } from '../../lib/ipc';
import { onPhone } from '../../lib/phone';
import { strings } from '../../lib/strings';
import own from '../parental/Parental.module.css';
import { cloudName } from './cloudName';
import { CloudMove, type CloudMoveStage } from './CloudMove';
import { CloudPick, type CloudPickValue } from './CloudPick';
import { CloudWait } from './CloudWait';
import { RateMeter } from './rate';
import styles from './SyncSettings.module.css';

/** A move of the worlds between clouds, with what its window shows. */
interface Moving {
  at: CloudMoveStage;
  from: SyncCloudProvider;
  to: SyncCloudProvider;
  count: number;
  bytes: number;
}

const t = strings.sync;

const CONNECT_PROBLEMS: readonly SyncConnectProblem[] = [
  'cancelled',
  'declined',
  'unavailable',
  'later',
];

function connectProblemOf(error: unknown): SyncConnectProblem {
  return CONNECT_PROBLEMS.find((p) => p === error) ?? 'later';
}

/** Settings → Sync's "Where worlds are kept": the cloud the worlds go to. */
export function WorldsCloud({
  view,
  onView,
}: {
  view: SyncView;
  onView: (view: SyncView) => void;
}) {
  const [picking, setPicking] = useState(false);
  const [pick, setPick] = useState<CloudPickValue>('onedrive');
  const [waiting, setWaiting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<SyncConnectProblem | null>(null);
  /** The cloud the shown problem is about: the one a connect asked for, or the
   * connected one for everything else. */
  const [asked, setAsked] = useState<SyncCloudProvider | null>(null);
  const cloud = view.cloud;
  const about = asked ?? cloud?.provider ?? 'onedrive';
  /** The move of the worlds between clouds, from the question to "Done"; it goes on
   * while its window is hidden. */
  const [moving, setMoving] = useState<Moving | null>(null);
  const [moveHidden, setMoveHidden] = useState(false);
  const [bringing, setBringing] = useState<string | null>(null);
  /** The cloud the account's worlds are in, when not the one connected here. */
  const phone = onPhone();
  const elsewhere: SyncCloudProvider | null =
    view.cloudProblem === 'in_onedrive'
      ? 'onedrive'
      : view.cloudProblem === 'in_google'
        ? 'google'
        : null;
  const list = cloud?.list ?? [];
  const listBytes = list.reduce((sum, w) => sum + w.bytes, 0);
  /** A move this window started and still waits on; one found running is followed
   * through the view instead. */
  const [waitingOnMove, setWaitingOnMove] = useState(false);
  const going = moving?.at.stage === 'moving' ? moving.at : null;
  const meter = useRef(new RateMeter());
  const [rate, setRate] = useState<number | null>(null);
  const shownPercent =
    going === null ? 0 : Math.floor((going.bytes * 100) / Math.max(going.total, 1));

  // A move that runs while this screen opens (it was left, or its window hidden)
  // comes back as a button; one that ends while nothing waits on it says so.
  // eslint-disable-next-line @typescript-eslint/no-unnecessary-condition -- an older core sends none
  const running = view.moving ?? null;
  const [seenRunning, setSeenRunning] = useState<typeof running | undefined>(undefined);
  if (running !== seenRunning) {
    setSeenRunning(running);
    if (!waitingOnMove) {
      if (running !== null) {
        if (moving !== null) {
          setMoving({ ...moving, at: running });
        } else {
          setMoveHidden(running.stage === 'moving');
          setMoving({
            at: running,
            from: elsewhere ?? (cloud?.provider === 'google' ? 'onedrive' : 'google'),
            to: cloud?.provider ?? 'google',
            count: cloud?.worlds ?? 0,
            bytes: running.stage === 'moving' ? running.total : listBytes,
          });
        }
      } else if (
        moving !== null &&
        (moving.at.stage === 'moving' || moving.at.stage === 'signIn')
      ) {
        setMoveHidden(false);
        if (elsewhere === null) {
          setMoving({ ...moving, at: { stage: 'done' } });
        } else {
          setMoving(null);
          setProblem('later');
        }
      }
    }
  }

  useEffect(
    () =>
      onSyncMove((step) => {
        setMoving((now) => (now === null ? now : { ...now, at: step }));
        setRate(step.stage === 'moving' ? meter.current.add(step.bytes) : null);
      }),
    [],
  );

  const move = () => {
    setAsked(null);
    setMoving((now) => (now === null ? now : { ...now, at: { stage: 'signIn' } }));
    setWaitingOnMove(true);
    ipc
      .syncCloudMove()
      .then((next) => {
        onView(next);
        setMoveHidden(false);
        setMoving((now) => (now === null ? now : { ...now, at: { stage: 'done' } }));
      })
      .catch((error: unknown) => {
        setMoving(null);
        setMoveHidden(false);
        if (connectProblemOf(error) !== 'cancelled') setProblem('later');
      })
      .finally(() => {
        setWaitingOnMove(false);
      });
  };

  const closeMove = () => {
    if (moving === null) return;
    switch (moving.at.stage) {
      case 'signIn':
        void ipc.syncCloudCancel().catch(() => undefined);
        break;
      case 'moving':
        setMoveHidden(true);
        break;
      default:
        setMoving(null);
    }
  };

  const bring = (key: string) => {
    setAsked(null);
    setBringing(key);
    ipc
      .syncWorldBring(key)
      .then(onView)
      .catch(() => {
        setProblem('later');
      })
      .finally(() => {
        setBringing(null);
      });
  };

  const connect = (provider: SyncCloudProvider) => {
    setPicking(false);
    setWaiting(true);
    setProblem(null);
    setAsked(provider);
    ipc
      .syncCloudConnect(provider)
      .then((next) => {
        setAsked(null);
        onView(next);
      })
      .catch((error: unknown) => {
        const said = connectProblemOf(error);
        if (said !== 'cancelled') setProblem(said);
      })
      .finally(() => {
        setWaiting(false);
      });
  };

  const disconnect = () => {
    setPicking(false);
    setProblem(null);
    setAsked(null);
    if (cloud === null) return;
    setBusy(true);
    ipc
      .syncCloudDisconnect()
      .then(onView)
      .catch(() => {
        setProblem('later');
      })
      .finally(() => {
        setBusy(false);
      });
  };

  const open = () => {
    setPick(cloud?.provider ?? 'onedrive');
    setPicking(true);
  };

  const shownProblem = (() => {
    if (problem !== null) {
      const said = problem === 'cancelled' ? 'later' : problem;
      return t.cloudProblem[said]({ cloud: cloudName(about) });
    }
    switch (view.cloudProblem) {
      case null:
      case 'later':
        return null;
      case 'in_onedrive':
      case 'in_google':
        return t.cloudProblem[view.cloudProblem];
      default:
        return t.cloudProblem[view.cloudProblem]({
          cloud: cloudName(cloud?.provider ?? 'onedrive'),
        });
    }
  })();

  return (
    <>
      {cloud === null ? (
        <Panel
          title={t.cloudTitle}
          level={3}
          action={
            <Button variant="primary" size="small" disabled={waiting} onClick={open}>
              <Icon name="cloud" size={16} />
              {t.cloudChoose}
            </Button>
          }
        >
          <p className={own.muted}>{t.cloudNone}</p>
          {shownProblem !== null && <Notice tone="warning">{shownProblem}</Notice>}
        </Panel>
      ) : (
        <Panel
          title={t.cloudTitle}
          level={3}
          aside={<Tag tone="success">{cloudName(cloud.provider)}</Tag>}
          asideAtTitle
          action={
            <Button size="small" disabled={waiting || busy} onClick={open}>
              <Icon name="cloud" size={16} />
              {t.cloudChange}
            </Button>
          }
        >
          <Facts>
            {cloud.used !== null && <Fact term={t.cloudUsed}>{formatBytes(cloud.used)}</Fact>}
            <Fact term={t.cloudWorlds}>{cloud.worlds}</Fact>
          </Facts>
          <p className={own.muted}>
            {cloud.provider === 'google'
              ? t.cloudFolderGoogle
              : t.cloudFolder({ app: strings.brand.name })}
          </p>
          {/* While the worlds move, the warning that they are elsewhere is what it fixes. */}
          {shownProblem !== null && (moving === null || elsewhere === null) && (
            <Notice tone="warning">{shownProblem}</Notice>
          )}
          {view.cloudProblem === 'other_account' && problem === null && (
            <div>
              <Button
                variant="primary"
                size="small"
                disabled={waiting || busy}
                onClick={() => {
                  connect(cloud.provider);
                }}
              >
                <Icon name="cloud" size={16} />
                {t.cloudOther}
              </Button>
            </div>
          )}
          {elsewhere !== null && (
            <div>
              {moving !== null && moveHidden ? (
                <Button
                  variant="primary"
                  size="small"
                  onClick={() => {
                    setMoveHidden(false);
                  }}
                >
                  <Icon name="cloud" size={16} />
                  {t.moveShow({ percent: shownPercent })}
                </Button>
              ) : (
                <Button
                  variant="primary"
                  size="small"
                  disabled={moving !== null}
                  onClick={() => {
                    setMoving({
                      at: { stage: 'ask' },
                      from: elsewhere,
                      to: cloud.provider,
                      count: cloud.worlds,
                      bytes: listBytes,
                    });
                  }}
                >
                  <Icon name="cloud" size={16} />
                  {t.moveTo({ cloud: cloudName(cloud.provider) })}
                </Button>
              )}
            </div>
          )}
        </Panel>
      )}
      {cloud !== null && elsewhere === null && list.length > 0 && (
        <Panel title={t.cloudList} level={3} count={list.length}>
          <ul className={styles.devices}>
            {list.map((w) => (
              <li key={w.key} className={styles.item}>
                <span className={styles.device}>
                  <Icon name="worlds" size={18} />
                  <span className={styles.deviceText}>
                    <strong>
                      <bdi>{w.name}</bdi>
                    </strong>
                    <span className={own.muted}>
                      {[
                        w.install,
                        formatBytes(w.bytes),
                        w.device === null ? null : t.cloudFrom({ device: w.device }),
                      ]
                        .filter((p) => p !== null)
                        .join(' · ')}
                    </span>
                  </span>
                  {w.here ? (
                    phone ? (
                      <span className={own.muted} title={t.cloudHere}>
                        <Icon name="check" size={18} />
                        <span className={a11y.visuallyHidden}>{t.cloudHere}</span>
                      </span>
                    ) : (
                      <span className={own.muted}>{t.cloudHere}</span>
                    )
                  ) : (
                    <Button
                      size="small"
                      disabled={bringing !== null}
                      aria-label={phone ? t.cloudBring : undefined}
                      title={phone ? t.cloudBring : undefined}
                      onClick={() => {
                        bring(w.key);
                      }}
                    >
                      <Icon name="downloads" size={16} />
                      {!phone && t.cloudBring}
                    </Button>
                  )}
                </span>
              </li>
            ))}
          </ul>
        </Panel>
      )}
      {moving !== null && !moveHidden && (
        <CloudMove
          from={cloudName(moving.from)}
          to={cloudName(moving.to)}
          fromCloud={moving.from}
          toCloud={moving.to}
          count={moving.count}
          bytes={moving.bytes}
          at={moving.at}
          rate={rate}
          onMove={move}
          onReopen={() => {
            void ipc.syncCloudReopen().catch(() => undefined);
          }}
          onClose={closeMove}
        />
      )}
      {picking && (
        <CloudPick
          pick={pick}
          onPick={setPick}
          onConfirm={() => {
            if (pick === 'none') disconnect();
            else connect(pick);
          }}
          onClose={() => {
            setPicking(false);
          }}
        />
      )}
      {waiting && (
        <CloudWait
          provider={about}
          onReopen={() => {
            void ipc.syncCloudReopen().catch(() => undefined);
          }}
          onCancel={() => {
            void ipc.syncCloudCancel().catch(() => undefined);
          }}
        />
      )}
    </>
  );
}
