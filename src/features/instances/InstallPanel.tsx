import { Button } from '../../components/Button';
import { ProgressBar } from '../../components/ProgressBar';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type {
  ActiveActivity,
  InstanceSummary,
  NetworkStatus,
  OperationProgress,
  OperationResult,
  QueuedOperation,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './Instances.module.css';
import { localizeError } from '../../lib/strings';
import { AsideApproval } from '../network/AsideApproval';
import { isCopyFailure } from '../undo/copyGuard';
import { ErrorHelp } from '../diagnostics/ErrorHelp';
import { tooBig, useInstallSize } from '../space/installSize';
import { SpaceNotice } from '../space/SpaceNotice';
import { isDiskFull } from '../space/spaceStore';
import { isRosettaRequired, openRosettaGuide } from '../diagnostics/rosettaStore';

interface InstallPanelProps {
  instance: InstanceSummary;
  activeOperation: ActiveActivity | null;
  progress: OperationProgress | null;
  recentOperations: OperationResult[];
  /** Installs and repairs waiting their turn. */
  queue?: QueuedOperation[];
  /** Offline, installs and repairs wait for the connection. */
  network?: NetworkStatus;
  /** The game started again by itself in another graphics mode. */
  restarted?: boolean;
}

const t = strings.install;

function ProgressView({ progress }: { progress: OperationProgress }) {
  const total = progress.totalDownloadBytes;
  return (
    <div className={styles.progress}>
      <p role="status" className={styles.phase}>
        {t.phase[progress.phase]}
      </p>
      {total !== null && total > 0 && (
        <>
          <ProgressBar
            label={t.progressLabel}
            max={total}
            value={Math.min(progress.downloadedBytes, total)}
          />
          <p className={styles.muted}>
            {t.bytes({ done: formatBytes(progress.downloadedBytes), total: formatBytes(total) })}
            {progress.bytesPerSecond !== null &&
              ` · ${t.speed({ rate: formatBytes(progress.bytesPerSecond) })}`}
          </p>
        </>
      )}
      {progress.totalFiles !== null && (
        <p className={styles.muted}>
          {t.files({ done: progress.verifiedFiles, total: progress.totalFiles })}
        </p>
      )}
    </div>
  );
}

function ResultView({
  result,
  name,
  onRetryWithoutCopy,
  retrying,
}: {
  result: OperationResult;
  /** The installation's name, for "Not enough space". */
  name: string;
  onRetryWithoutCopy: (instanceId: string) => void;
  retrying: boolean;
}) {
  switch (result.outcome) {
    case 'succeeded': {
      const p = strings.mods.pack;
      return (
        <Notice tone="info">
          <p>
            {t.result.succeeded({
              kind: result.kind,
              files: result.downloadedFiles,
              bytes: formatBytes(result.networkBytes),
              reused: result.reusedFiles,
            })}
          </p>
          {result.pack != null && result.pack.keptYours > 0 && (
            <p>{p.keptYours({ count: result.pack.keptYours })}</p>
          )}
          {result.pack != null && result.pack.leftOut > 0 && (
            <p>{p.leftOut({ count: result.pack.leftOut })}</p>
          )}
          {result.pack != null && result.pack.removedByYou > 0 && (
            <p>{p.removedByYou({ count: result.pack.removedByYou })}</p>
          )}
          {result.pack != null && result.pack.pinned > 0 && (
            <p>{p.pinnedKept({ count: result.pack.pinned })}</p>
          )}
        </Notice>
      );
    }
    case 'cancelled':
      return <Notice tone="warning">{t.result.cancelled}</Notice>;
    case 'interrupted':
      return <Notice tone="warning">{t.result.interrupted}</Notice>;
    case 'failed':
      if (isDiskFull(result.error))
        return (
          <SpaceNotice
            error={result.error}
            instanceId={result.kind === 'install' ? result.instanceId : null}
            name={name}
          />
        );
      return (
        <Notice tone="danger">
          <p>{result.error ? localizeError(result.error) : t.result.interrupted}</p>
          {result.instanceId !== null && isCopyFailure(result.error) && (
            <div className={forms.actions}>
              <Button
                size="small"
                disabled={retrying}
                onClick={() => {
                  if (result.instanceId !== null) onRetryWithoutCopy(result.instanceId);
                }}
              >
                {strings.downloads.retryWithoutCopy}
              </Button>
            </div>
          )}
          {isRosettaRequired(result.error) && (
            <div className={forms.actions}>
              <Button
                size="small"
                onClick={() => {
                  openRosettaGuide(result.operationId);
                }}
              >
                {strings.rosetta.howToInstall}
              </Button>
            </div>
          )}
          <ErrorHelp
            code={result.error?.code}
            diagnosticId={result.error?.diagnosticId}
            category="install"
          />
        </Notice>
      );
  }
}

/**
 * One installation's state, progress, queue and last result, with Cancel. It sits in
 * the chosen installation's panel under its toolbar (Verify files is there); Play,
 * Install, Repair and "Play as" live in the launch bar.
 */
export function InstallPanel({
  instance,
  activeOperation,
  progress,
  recentOperations,
  queue = [],
  network = 'online',
  restarted = false,
}: InstallPanelProps) {
  const cancel = useCommand((requestId: string, operationId: string) =>
    ipc.cancelOperation(operationId, requestId),
  );
  const retryWithoutCopy = useCommand((requestId: string, id: string) =>
    ipc.modsRetryPackWithoutCopy(id, requestId),
  );
  const mine = activeOperation?.instanceId === instance.id ? activeOperation : null;
  const otherBusy = activeOperation !== null && mine === null;
  const offline = network === 'offline';
  // While something else runs, install and repair wait in the queue.
  const queued = queue.find((q) => q.instanceId === instance.id) ?? null;
  const ownProgress = mine !== null && progress?.operationId === mine.operationId ? progress : null;
  const last = recentOperations.find((r) => r.instanceId === instance.id) ?? null;
  const health = instance.health;
  // Before an install: a disk too full for it says so at once.
  const size = useInstallSize(instance.id, health === 'not_installed' && mine === null);
  const fullBefore =
    mine === null && tooBig(size) && !(last?.outcome === 'failed' && isDiskFull(last.error));

  return (
    <div className={styles.state}>
      {restarted && <Notice tone="info">{t.graphicsRestarted}</Notice>}
      {/* Ready, the words about repair wait behind the "?" of Verify files; not_installed needs no source notice. */}
      {health !== 'ready' && health !== 'not_installed' && (
        <p className={styles.explain}>
          {t.explain[health]} {t.userData}
        </p>
      )}
      {mine?.kind === 'launch' && <p role="status">{t.gameRunning}</p>}
      {mine !== null && mine.kind !== 'launch' && (
        <>
          {ownProgress !== null ? (
            <ProgressView progress={ownProgress} />
          ) : (
            <p role="status">{t.phase.resolving}</p>
          )}
          <div className={forms.actions}>
            {ownProgress?.approval && (
              <AsideApproval operationId={ownProgress.operationId} size="normal" />
            )}
            <Button
              disabled={cancel.pending || ownProgress?.phase === 'cancel_requested'}
              onClick={() => void cancel.run(mine.operationId)}
            >
              {ownProgress?.phase === 'cancel_requested' ? t.cancelling : t.cancel}
            </Button>
          </div>
        </>
      )}
      {mine === null && last !== null && (
        <ResultView
          result={last}
          name={instance.displayName}
          retrying={retryWithoutCopy.pending}
          onRetryWithoutCopy={(id) => {
            if (!retryWithoutCopy.pending) void retryWithoutCopy.run(id);
          }}
        />
      )}
      {fullBefore && size !== null && <SpaceNotice size={size} name={instance.displayName} />}
      {offline && mine === null && <Notice tone="warning">{t.offline}</Notice>}
      {queued !== null ? (
        <Notice tone="info">
          <p>{offline ? strings.downloads.waitingForNetwork : strings.downloads.queued}</p>
          <div className={forms.actions}>
            <Button disabled={cancel.pending} onClick={() => void cancel.run(queued.queueId)}>
              {strings.downloads.remove}
            </Button>
          </div>
        </Notice>
      ) : (
        otherBusy && <Notice tone="info">{t.otherBusy}</Notice>
      )}
      {cancel.error !== null && <Notice tone="danger">{cancel.error}</Notice>}
    </div>
  );
}
