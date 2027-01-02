import { ErrorLine } from '../../components/ErrorLine';
import { useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useBackCloses } from '../../app/useBackCloses';
import { Button } from '../../components/Button';
import { HelpTip } from '../../components/HelpTip';
import { Icon } from '../../components/Icon';
import { InstanceTile } from '../../components/InstanceTile';
import { ProgressBar } from '../../components/ProgressBar';
import { StatusBadge, type StatusTone } from '../../components/StatusBadge';
import type { AppSnapshot, ContentJobView, OperationKind, Outcome } from '../../lib/contracts';
import { formatBytes, progressPercent } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { trafficTotal } from '../../lib/traffic';
import { useCommand } from '../../lib/useCommand';
import { gameLabel } from '../instances/loaderLabel';
import { onPhone } from '../instances/onPhone';
import { AsideApproval } from '../network/AsideApproval';
import { PUBLIC_MIRROR } from '../network/DownloadSourceSettings';
import { sourceNames } from '../network/sourceNames';
import { CloudMark } from '../sync/CloudMark';
import { cloudName, speedText, unbroken } from '../sync/cloudName';
import { useCloudTransfer } from '../sync/useCloudTransfer';
import { isCopyFailure, withCopy } from '../undo/copyGuard';
import {
  around,
  detailSentences,
  packNotes,
  percentTail,
  resultLine,
  stateLine,
} from './operationText';
import styles from './DownloadManager.module.css';

const t = strings.downloads;
/** How long each file name stays in the rotating line. */
const ROTATE_MS = 1200;
/** How often the month's traffic is read again while the panel is open. */
const TRAFFIC_MS = 5000;
const MIB = 1024 * 1024;
/** Operations the download manager follows. */
const DOWNLOADS: OperationKind[] = ['install', 'repair'];
const TONES: Record<Outcome, StatusTone> = {
  succeeded: 'success',
  failed: 'danger',
  cancelled: 'neutral',
  interrupted: 'warning',
};

/**
 * Shows the files being downloaded one after another. The name changes only on
 * its own beat, not with every progress update, so each one can be read.
 */
function RotatingName({ names }: { names: string[] }) {
  const latest = useRef(names);
  const [shown, setShown] = useState<string | null>(names[0] ?? null);
  useEffect(() => {
    latest.current = names;
  }, [names]);
  useEffect(() => {
    const timer = setInterval(() => {
      setShown((current) => {
        const list = latest.current;
        if (list.length === 0) return null;
        const index = current === null ? -1 : list.indexOf(current);
        return list[(index + 1) % list.length] ?? null;
      });
    }, ROTATE_MS);
    return () => {
      clearInterval(timer);
    };
  }, []);
  if (names.length === 0) return null;
  const name = shown ?? names[0] ?? '';
  // Only the name is in mono, left to right; the words around it are the language's.
  const [before, after] = around((value) => t.file({ name: value }));
  return (
    <span>
      {before}
      <span className={styles.file} dir="ltr" key={name}>
        {name}
      </span>
      {after}
    </span>
  );
}

/** "Metered connection: 1.2 GiB of 5.0 GiB downloaded this month", read while it shows. */
function MeteredLine({ limitMib }: { limitMib: number }) {
  const [used, setUsed] = useState<number | null>(null);
  useEffect(() => {
    let live = true;
    const read = () => {
      ipc
        .getTraffic()
        .then((summary) => {
          if (live) setUsed(trafficTotal(summary.thisMonth));
        })
        .catch(() => {
          // Settings → Network says why; here the line just waits for the next read.
        });
    };
    read();
    const timer = setInterval(read, TRAFFIC_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, []);
  if (used === null) return null;
  return (
    <p className={styles.hint}>
      {limitMib > 0
        ? t.metered({ used: formatBytes(used), limit: formatBytes(limitMib * MIB) })
        : t.meteredNoLimit({ used: formatBytes(used) })}
    </p>
  );
}

/** An installation's tile, or an empty outline once it was removed. */
/** What a job of the content queue does, as its row says it. */
function contentWhat(job: ContentJobView): string {
  return t.content.what({ kind: job.kind, title: job.title, total: job.total });
}

/** How far a running job is: its steps, or its files' bytes. */
function contentPercent(job: ContentJobView): number | null {
  if (job.total > 0) return Math.min(100, Math.floor((job.done * 100) / job.total));
  if (job.phase === 'downloading' && job.totalBytes > 0)
    return Math.min(100, Math.floor((job.bytes * 100) / job.totalBytes));
  return null;
}

function contentProgress(job: ContentJobView): string {
  if (job.total > 0)
    return job.failed > 0
      ? t.content.stepsFailed({ done: job.done, total: job.total, failed: job.failed })
      : t.content.steps({ done: job.done, total: job.total });
  const percent = contentPercent(job);
  return `${t.content.phase({ phase: job.phase ?? 'starting' })}${
    percent === null ? '' : t.percentTail({ percent })
  }`;
}

function contentDone(job: ContentJobView): string {
  // A folder's job: what went in, or what came out again.
  if (job.kind === 'fav_install') {
    if (job.undone !== undefined && job.undone !== null)
      return `${strings.mods.favs.undone({ count: job.undone })}.`;
    const line = `${strings.mods.favs.installedCount({ count: job.done })}.`;
    return job.failed > 0 ? `${line} ${t.content.favSkipped({ count: job.failed })}` : line;
  }
  const line = t.content.done({
    kind: job.kind,
    title: job.title,
    world: job.world ?? '',
    updated: Math.max(job.total - job.failed, 0),
    total: job.total,
  });
  return (job.kind === 'mood_update' || job.kind === 'mood_add') && job.failed > 0
    ? `${line} ${strings.instances.moods.skipped({ count: job.failed })}`
    : line;
}

function Tile({ id }: { id: string | null }) {
  return id === null ? (
    <span className={styles.noTile} aria-hidden="true" />
  ) : (
    <InstanceTile id={id} size={32} />
  );
}

/**
 * The download manager: a row of the rail with the percent of the running
 * install or repair, and a panel beside the rail with it (phase, bar, bytes, speed,
 * files and the names of files being fetched), the queue waiting behind it, recent
 * results and, on a metered connection, the month's traffic. While the game runs,
 * a line says downloads go quieter, with "Faster".
 */
export function DownloadManager({
  snapshot,
  closeSignal = 0,
  onSheet,
}: {
  snapshot: AppSnapshot;
  /** Changes when another menu of the rail opens (More): the panel closes for it. */
  closeSignal?: number;
  /** A phone: the panel opens as a sheet over the page, so the drawer closes. */
  onSheet?: () => void;
}) {
  const sheet = onPhone();
  const [open, setOpen] = useState(false);
  const [heardSignal, setHeardSignal] = useState(closeSignal);
  if (closeSignal !== heardSignal) {
    setHeardSignal(closeSignal);
    setOpen(false);
  }
  const buttonRef = useRef<HTMLButtonElement>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const headingId = useId();
  const cancel = useCommand((requestId: string, id: string) => ipc.cancelOperation(id, requestId));
  const cancelPreparing = useCommand((requestId: string, id: string) =>
    ipc.modsCancelPreparingPack(id, requestId),
  );
  const retryWithoutCopy = useCommand((requestId: string, id: string) =>
    ipc.modsRetryPackWithoutCopy(id, requestId),
  );
  const cancelContent = useCommand((requestId: string, id: string) =>
    ipc.modsCancelContent(id, requestId),
  );
  const retryContent = useCommand((requestId: string, id: string) =>
    ipc.modsRetryContentWithoutCopy(id, requestId),
  );
  // "Take out what went in" of a folder's job, kept first as any removal is.
  const undoFav = useCommand((_requestId: string, job: ContentJobView) =>
    withCopy(job.instanceId, (withoutCopy) => ipc.modsFavUndo(job.id, withoutCopy)),
  );
  const faster = useCommand(() => ipc.fasterDownloads());
  const active =
    snapshot.activeOperation !== null && DOWNLOADS.includes(snapshot.activeOperation.kind)
      ? snapshot.activeOperation
      : null;
  const progress =
    active !== null && snapshot.operationProgress?.operationId === active.operationId
      ? snapshot.operationProgress
      : null;
  const preparingPacks = snapshot.preparingPacks ?? [];
  const preparingLive = preparingPacks.filter((p) => p.state === 'preparing');
  // The content queue: the job that runs, those waiting, and the last ones over.
  const contentJobs = snapshot.contentJobs ?? [];
  const contentRunning = contentJobs.find((j) => j.state === 'running') ?? null;
  const contentWaiting = contentJobs.filter((j) => j.state === 'waiting');
  const contentOver = contentJobs
    .filter((j) => j.state === 'done' || j.state === 'failed')
    .reverse()
    .slice(0, 3);
  const { transfer, rate } = useCloudTransfer();
  const cloudPercent =
    transfer === null ? null : Math.floor((transfer.bytes * 100) / Math.max(transfer.total, 1));
  // The rail shows the install's percent first, a world's while none runs.
  const percent = progressPercent(progress) ?? (active === null ? cloudPercent : null);
  const find = (id: string | null) => snapshot.instances.find((i) => i.id === id);
  const tileOf = (id: string | null) => (find(id) === undefined ? null : id);
  const name = (id: string | null) => find(id)?.displayName ?? t.unknown;
  // Installations often share a name; then the version tells them apart.
  const shared = (id: string | null) => {
    const instance = find(id);
    if (instance === undefined) return null;
    const same = snapshot.instances.filter((i) => i.displayName === instance.displayName);
    return same.length > 1 ? gameLabel(instance) : null;
  };
  const queue = snapshot.queue;
  const waitingCount = queue.length + contentWaiting.length;
  const recent = snapshot.recentOperations.slice(0, 3);
  const offline = snapshot.network === 'offline';
  // A download that waits for permission asks in a dialog of its own; the
  // row shows it waits.
  const asking = progress?.approval ? progress.operationId : null;
  const cancelling = progress?.phase === 'cancel_requested';
  // The percent shows beside the name; the name itself stays, so a screen reader does
  // not read the focused row again at every percent.
  const shown = percent === null ? t.title : `${t.title} ${t.percent({ percent })}`;
  const details = detailSentences(progress);
  const badgeCount = waitingCount + preparingLive.length + (contentRunning === null ? 0 : 1);

  useEffect(() => {
    if (open) headingRef.current?.focus();
  }, [open]);
  // Closing puts the focus back on the row.
  const close = () => {
    setOpen(false);
    buttonRef.current?.focus();
  };
  useBackCloses(
    open && sheet,
    () => {
      setOpen(false);
    },
    'overlay',
  );
  const stop = (id: string) => {
    if (!cancel.pending) void cancel.run(id);
  };

  // The name a screen reader says: with the version too where the row shows it.
  const fullName = (id: string | null) => {
    const version = shared(id);
    return version === null ? name(id) : `${name(id)} ${version}`;
  };
  const nameLine = (id: string | null) => {
    const version = shared(id);
    return (
      <>
        {name(id)}
        {version !== null && (
          <span className={styles.version}>
            {' '}
            <bdi>{version}</bdi>
          </span>
        )}
      </>
    );
  };

  const panel = (
    <section
      className={sheet ? [styles.panel, styles.sheet].join(' ') : styles.panel}
      aria-labelledby={headingId}
    >
      <div className={styles.head}>
        <h2 id={headingId} ref={headingRef} className={styles.title} tabIndex={-1}>
          {t.title}
        </h2>
        <button
          type="button"
          className={styles.close}
          aria-label={t.close}
          title={t.close}
          onClick={close}
        >
          <Icon name="x" size={18} />
        </button>
      </div>
      {snapshot.quiet.slowed && (
        <div className={styles.source}>
          <p className={styles.hint} role="status">
            {t.quiet}
          </p>
          <Button
            variant="ghost"
            size="small"
            title={t.fasterTitle}
            aria-disabled={faster.pending || undefined}
            onClick={() => {
              if (!faster.pending) void faster.run();
            }}
          >
            {t.faster}
          </Button>
        </div>
      )}
      {(snapshot.update.phase === 'downloading' || snapshot.update.phase === 'ready') &&
        snapshot.update.version !== null && (
          <div className={styles.card}>
            <p className={styles.name}>
              {strings.updates.manager({ version: snapshot.update.version })}
            </p>
            {snapshot.update.phase === 'ready' ? (
              <p className={styles.hint}>
                {navigator.userAgent.includes('Android')
                  ? strings.updates.readyShortPhone
                  : snapshot.update.restartOnly
                    ? strings.updates.readyShortRestart
                    : strings.updates.readyShort}
              </p>
            ) : (
              <ProgressBar
                value={snapshot.update.downloaded}
                max={snapshot.update.total ?? undefined}
                label={strings.updates.manager({ version: snapshot.update.version })}
              />
            )}
          </div>
        )}
      {snapshot.mirroredHosts.length > 0 && (
        <p className={styles.hint} role="status">
          {strings.mirror.inUse({ sites: sourceNames(snapshot.mirroredHosts).join(', ') })}
        </p>
      )}
      {snapshot.publicMirror && (
        <div className={styles.source}>
          <p className={styles.hint} role="status">
            {strings.mirror.publicInUse({ name: PUBLIC_MIRROR })}
          </p>
          <Button
            variant="ghost"
            size="small"
            onClick={() => void ipc.openExternal('public_mirror').catch(() => undefined)}
          >
            {strings.mirror.publicAbout({ name: PUBLIC_MIRROR })}
          </Button>
        </div>
      )}
      {transfer !== null && (
        <div className={styles.card}>
          <div className={styles.row}>
            <span className={styles.cloudTile} aria-hidden="true">
              <CloudMark provider={transfer.cloud} size={20} />
            </span>
            <div className={styles.what}>
              <p className={styles.name}>
                {strings.sync.transfer[transfer.way]({ cloud: cloudName(transfer.cloud) })}
              </p>
              <p className={[styles.hint, styles.numbers].join(' ')}>
                <bdi>{transfer.name}</bdi>
                {' · '}
                {strings.sync.moveCount({
                  done: unbroken(transfer.bytes),
                  count: unbroken(transfer.total),
                })}
                {rate !== null && ` · ${speedText(rate)}`}
              </p>
            </div>
          </div>
          <ProgressBar
            value={transfer.bytes}
            max={Math.max(transfer.total, 1)}
            label={strings.sync.transfer[transfer.way]({ cloud: cloudName(transfer.cloud) })}
          />
        </div>
      )}
      {active === null &&
        queue.length === 0 &&
        preparingPacks.length === 0 &&
        contentJobs.length === 0 &&
        transfer === null && <p className={styles.hint}>{t.none}</p>}
      {preparingPacks.map((prep) => (
        <div key={prep.id} className={styles.card}>
          <div className={styles.row}>
            <span className={styles.noTile} aria-hidden="true" />
            <div className={styles.what}>
              <p className={styles.name}>{prep.displayName}</p>
              <p className={[styles.hint, styles.numbers].join(' ')}>
                {prep.state === 'failed'
                  ? (prep.error ?? strings.mods.pack.failures.other)
                  : prep.total > 0
                    ? t.preparingPackCount({ kept: prep.kept, total: prep.total })
                    : t.preparingPack}
              </p>
            </div>
            <Button
              variant="secondary"
              size="small"
              aria-disabled={cancelPreparing.pending || undefined}
              onClick={() => {
                if (!cancelPreparing.pending) void cancelPreparing.run(prep.id);
              }}
            >
              {prep.state === 'failed' ? t.remove : t.cancel}
            </Button>
          </div>
          {prep.state === 'preparing' && prep.total > 0 && (
            <ProgressBar
              value={Math.min(prep.kept, prep.total)}
              max={prep.total}
              label={t.progress}
            />
          )}
        </div>
      ))}
      {active !== null && (
        <div className={styles.card}>
          <div className={styles.row}>
            <Tile id={tileOf(active.instanceId)} />
            <div className={styles.what}>
              <p className={styles.name}>{nameLine(active.instanceId)}</p>
              <p className={[styles.hint, styles.numbers].filter(Boolean).join(' ')}>
                {stateLine(active.kind, progress)}
                {percentTail(progress)}
              </p>
            </div>
            <Button
              variant="secondary"
              size="small"
              aria-disabled={cancel.pending || cancelling || undefined}
              onClick={() => {
                if (!cancelling) stop(active.operationId);
              }}
            >
              {cancelling ? strings.install.cancelling : t.cancel}
            </Button>
          </div>
          <ProgressBar value={percent} label={t.progress} />
          {(details.length > 0 || (progress?.currentFiles.length ?? 0) > 0) && (
            <p className={[styles.hint, styles.numbers].filter(Boolean).join(' ')}>
              {details.join(' ')}
              {details.length > 0 && progress !== null && progress.currentFiles.length > 0
                ? ' '
                : null}
              {progress !== null && <RotatingName names={progress.currentFiles} />}
            </p>
          )}
          {asking !== null && <AsideApproval operationId={asking} />}
        </div>
      )}
      {contentRunning !== null && (
        <div className={styles.card}>
          <div className={styles.row}>
            <Tile id={tileOf(contentRunning.instanceId)} />
            <div className={styles.what}>
              <p className={styles.name}>{nameLine(contentRunning.instanceId)}</p>
              <p className={[styles.hint, styles.numbers].join(' ')}>
                {contentWhat(contentRunning)}
              </p>
            </div>
            <Button
              variant="secondary"
              size="small"
              aria-disabled={cancelContent.pending || undefined}
              onClick={() => {
                if (!cancelContent.pending) void cancelContent.run(contentRunning.id);
              }}
            >
              {t.cancel}
            </Button>
          </div>
          <ProgressBar value={contentPercent(contentRunning)} label={t.progress} />
          <p className={[styles.hint, styles.numbers].join(' ')}>
            {contentProgress(contentRunning)}
          </p>
        </div>
      )}
      {waitingCount > 0 && (
        <div className={styles.group}>
          <h3 className={styles.label}>{t.queue({ count: waitingCount })}</h3>
          <ol className={styles.list}>
            {queue.map((item) => (
              <li key={item.queueId} className={styles.row}>
                <Tile id={tileOf(item.instanceId)} />
                <div className={styles.what}>
                  <p className={styles.name}>{nameLine(item.instanceId)}</p>
                  <p className={styles.hint}>
                    {offline
                      ? t.waitsForNetwork({ kind: item.kind })
                      : t.startsAfter({ kind: item.kind })}
                  </p>
                </div>
                <Button
                  variant="secondary"
                  size="small"
                  aria-label={t.removeNamed({ name: fullName(item.instanceId) })}
                  aria-disabled={cancel.pending || undefined}
                  onClick={() => {
                    stop(item.queueId);
                  }}
                >
                  {t.remove}
                </Button>
              </li>
            ))}
            {contentWaiting.map((job) => (
              <li key={job.id} className={styles.row}>
                <Tile id={tileOf(job.instanceId)} />
                <div className={styles.what}>
                  <p className={styles.name}>{nameLine(job.instanceId)}</p>
                  <p className={styles.hint}>{t.content.waiting({ what: contentWhat(job) })}</p>
                </div>
                <Button
                  variant="secondary"
                  size="small"
                  aria-label={t.content.removeNamed({ name: fullName(job.instanceId) })}
                  aria-disabled={cancelContent.pending || undefined}
                  onClick={() => {
                    if (!cancelContent.pending) void cancelContent.run(job.id);
                  }}
                >
                  {t.remove}
                </Button>
              </li>
            ))}
          </ol>
        </div>
      )}
      {(recent.length > 0 || contentOver.length > 0) && (
        <div className={styles.group}>
          <h3 className={styles.label}>{t.recent}</h3>
          <ul className={styles.list}>
            {contentOver.map((job) => (
              <li key={job.id} className={styles.row}>
                <Tile id={tileOf(job.instanceId)} />
                <div className={styles.what}>
                  <p className={styles.nameRow}>
                    <span className={styles.name}>{nameLine(job.instanceId)}</span>
                    <StatusBadge
                      tone={job.state === 'done' ? 'success' : 'danger'}
                      label={
                        strings.diagnostics.outcome[job.state === 'done' ? 'succeeded' : 'failed']
                      }
                      dot={false}
                    />
                  </p>
                  <p
                    className={[styles.hint, job.state === 'done' && styles.clamp]
                      .filter(Boolean)
                      .join(' ')}
                  >
                    {job.state === 'done'
                      ? contentDone(job)
                      : job.error === null
                        ? contentWhat(job)
                        : describeIpcError(job.error)}
                  </p>
                  {job.state === 'failed' && isCopyFailure(job.error) && (
                    <Button
                      variant="secondary"
                      size="small"
                      aria-disabled={retryContent.pending || undefined}
                      onClick={() => {
                        if (!retryContent.pending) void retryContent.run(job.id);
                      }}
                    >
                      {t.retryWithoutCopy}
                    </Button>
                  )}
                  {job.kind === 'fav_install' &&
                    job.state === 'done' &&
                    (job.undone ?? null) === null &&
                    (job.paths ?? []).length > 0 && (
                      <Button
                        variant="secondary"
                        size="small"
                        aria-disabled={undoFav.pending || undefined}
                        aria-busy={undoFav.pending || undefined}
                        onClick={() => {
                          if (!undoFav.pending) void undoFav.run(job);
                        }}
                      >
                        {strings.mods.favs.undo}
                      </Button>
                    )}
                </div>
              </li>
            ))}
            {recent.map((result) => (
              <li key={result.operationId} className={styles.row}>
                <Tile id={tileOf(result.instanceId)} />
                <div className={styles.what}>
                  <p className={styles.nameRow}>
                    <span className={styles.name}>{nameLine(result.instanceId)}</span>
                    <StatusBadge
                      tone={TONES[result.outcome]}
                      label={strings.diagnostics.outcome[result.outcome]}
                      dot={false}
                    />
                    {packNotes(result) !== '' && (
                      <HelpTip label={strings.diagnostics.outcome[result.outcome]}>
                        {packNotes(result)}
                      </HelpTip>
                    )}
                  </p>
                  {/* The whole reason: the row grows to hold it. */}
                  <p className={styles.hint}>{resultLine(result)}</p>
                  {result.outcome === 'failed' &&
                    result.instanceId !== null &&
                    isCopyFailure(result.error) && (
                      <Button
                        variant="secondary"
                        size="small"
                        aria-disabled={retryWithoutCopy.pending || undefined}
                        onClick={() => {
                          if (!retryWithoutCopy.pending && result.instanceId !== null) {
                            void retryWithoutCopy.run(result.instanceId);
                          }
                        }}
                      >
                        {t.retryWithoutCopy}
                      </Button>
                    )}
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
      {cancel.error !== null && <ErrorLine className={styles.error}>{cancel.error}</ErrorLine>}
      {(cancelContent.error ?? retryContent.error ?? undoFav.error) !== null && (
        <ErrorLine className={styles.error}>
          {cancelContent.error ?? retryContent.error ?? undoFav.error}
        </ErrorLine>
      )}
      {faster.error !== null && <ErrorLine className={styles.error}>{faster.error}</ErrorLine>}
      {snapshot.settings.metered && <MeteredLine limitMib={snapshot.settings.monthlyLimitMib} />}
    </section>
  );

  return (
    <div
      className={styles.slot}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && open && !event.defaultPrevented) close();
      }}
    >
      {open && !sheet && panel}
      {open &&
        sheet &&
        createPortal(
          <div
            onKeyDown={(event) => {
              if (event.key === 'Escape' && !event.defaultPrevented) close();
            }}
          >
            <div className={styles.sheetScrim} aria-hidden="true" onClick={close} />
            {panel}
          </div>,
          document.body,
        )}
      <button
        ref={buttonRef}
        type="button"
        className={styles.railButton}
        data-working={
          (active !== null && asking === null) ||
          preparingLive.length > 0 ||
          contentRunning !== null ||
          transfer !== null
            ? 'true'
            : undefined
        }
        data-asking={asking !== null ? 'true' : undefined}
        aria-label={t.title}
        aria-expanded={open}
        title={t.title}
        onClick={() => {
          if (open) close();
          else {
            setOpen(true);
            if (sheet) onSheet?.();
          }
        }}
      >
        <Icon name="downloads" className={styles.icon} />
        <span className={styles.railLabel} aria-hidden="true">
          {shown}
        </span>
        {badgeCount > 0 && <span className={styles.badge}>{badgeCount}</span>}
      </button>
    </div>
  );
}
