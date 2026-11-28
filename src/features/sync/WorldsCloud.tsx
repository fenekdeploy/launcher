import { useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { Fact, Facts } from '../../components/Facts';
import { Icon } from '../../components/Icon';
import { LoadingGrid } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import { Panel } from '../../components/Panel';
import { Tag } from '../../components/Tag';
import type { SyncConnectProblem, SyncView } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import own from '../parental/Parental.module.css';
import styles from './SyncSettings.module.css';

const t = strings.sync;

type Pick = 'onedrive' | 'google' | 'none';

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
  const [pick, setPick] = useState<Pick>('onedrive');
  const [waiting, setWaiting] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<SyncConnectProblem | null>(null);
  const cloud = view.cloud;

  const connect = () => {
    setPicking(false);
    setWaiting(true);
    setProblem(null);
    ipc
      .syncCloudConnect('onedrive')
      .then(onView)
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
    setPick('onedrive');
    setPicking(true);
  };

  const shownProblem =
    problem !== null
      ? t.cloudProblem[problem === 'cancelled' ? 'later' : problem]
      : view.cloudProblem !== null && view.cloudProblem !== 'later'
        ? t.cloudProblem[view.cloudProblem]
        : null;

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
          aside={<Tag tone="success">OneDrive</Tag>}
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
          <p className={own.muted}>{t.cloudFolder({ app: strings.brand.name })}</p>
          {shownProblem !== null && <Notice tone="warning">{shownProblem}</Notice>}
        </Panel>
      )}
      {picking && (
        <Dialog
          title={t.pickTitle}
          onClose={() => {
            setPicking(false);
          }}
        >
          <p className={dialog.hint}>{t.pickText}</p>
          <fieldset className={styles.picks} aria-label={t.pickTitle}>
            <Choice
              type="radio"
              name="worldsCloud"
              value="onedrive"
              checked={pick === 'onedrive'}
              title="OneDrive"
              hint={t.pickOneDriveHint}
              onChange={() => {
                setPick('onedrive');
              }}
            />
            <Choice
              type="radio"
              name="worldsCloud"
              value="google"
              checked={pick === 'google'}
              disabled
              title={t.pickGoogle}
              hint={t.pickGoogleHint}
            />
            <Choice
              type="radio"
              name="worldsCloud"
              value="none"
              checked={pick === 'none'}
              title={t.pickNone}
              hint={t.pickNoneHint}
              onChange={() => {
                setPick('none');
              }}
            />
          </fieldset>
          <div className={dialog.actions}>
            <Button variant="primary" size="small" onClick={pick === 'none' ? disconnect : connect}>
              {pick === 'none' ? t.done : t.connect}
            </Button>
            <Button
              size="small"
              onClick={() => {
                setPicking(false);
              }}
            >
              {t.cancel}
            </Button>
          </div>
        </Dialog>
      )}
      {waiting && (
        <Dialog
          title={t.waitTitle}
          onClose={() => {
            void ipc.syncCloudCancel().catch(() => undefined);
          }}
        >
          <p className={styles.wait} role="status">
            <LoadingGrid inButton={false} />
            <span>{t.waitText}</span>
          </p>
          <div className={dialog.actions}>
            <Button
              size="small"
              onClick={() => {
                void ipc.syncCloudReopen().catch(() => undefined);
              }}
            >
              <Icon name="link" size={16} />
              {t.reopen}
            </Button>
            <Button
              size="small"
              onClick={() => {
                void ipc.syncCloudCancel().catch(() => undefined);
              }}
            >
              {t.cancel}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
