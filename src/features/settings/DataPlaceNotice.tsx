import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import type { DataMoveProgress, DataPlace } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc, onDataMoveProgress } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import own from './DataPlaceNotice.module.css';

const t = strings.settings.dataPlace;

/**
 * The line about a data folder in a cloud, on a network drive or read-only:
 * "Move" copies the data to a safe folder and restarts the launcher; "Keep" quiets
 * the home screen for this folder (Settings still shows the line). After a move out
 * of a cloud it offers to free the old copy.
 */
export function DataPlaceNotice({ where }: { where: 'home' | 'settings' }) {
  const [place, setPlace] = useState<DataPlace | null>(null);
  const [progress, setProgress] = useState<DataMoveProgress | null>(null);
  const [freed, setFreed] = useState<number | null>(null);
  const keep = useCommand((requestId: string) => ipc.keepDataPlace(requestId));
  const move = useCommand((requestId: string) => ipc.moveDataToSafety(requestId));
  const free = useCommand((requestId: string, forget: boolean) =>
    ipc.freeOldData(forget, requestId),
  );

  useEffect(() => {
    let live = true;
    // Only a warning: a failure leaves the screen as it was.
    ipc
      .getDataPlace()
      .then((found) => {
        if (live) setPlace(found);
      })
      .catch(() => undefined);
    const stop = onDataMoveProgress(setProgress);
    return () => {
      live = false;
      stop();
    };
  }, []);

  if (freed !== null) {
    return <Notice tone="info">{t.freed({ size: formatBytes(freed) })}</Notice>;
  }
  if (place === null) return null;

  const { leftover, risk } = place;
  // A copy left by a move for room goes by itself (SpaceHost).
  if (leftover !== null && !leftover.auto && where === 'home') {
    return (
      <Notice
        tone="info"
        actions={
          <>
            <Button
              size="small"
              variant="primary"
              disabled={free.pending}
              onClick={() => {
                void free.run(false).then((bytes) => {
                  if (bytes !== undefined) setFreed(bytes);
                });
              }}
            >
              {t.free({ cloud: leftover.cloud ?? 'other', size: formatBytes(leftover.bytes) })}
            </Button>
            <Button
              size="small"
              disabled={free.pending}
              onClick={() => {
                void free.run(true).then((done) => {
                  if (done !== undefined) setPlace({ ...place, leftover: null });
                });
              }}
            >
              {t.notNow}
            </Button>
          </>
        }
      >
        <p>{t.moved}</p>
        {free.error !== null && <p>{free.error}</p>}
      </Notice>
    );
  }
  if (risk === null || (risk.kept && where === 'home')) return null;

  if (move.pending) {
    return (
      <Notice tone="info" live={false}>
        <p>
          {t.moving({
            done: formatBytes(progress?.bytes ?? 0),
            total: progress === null ? '…' : formatBytes(progress.total),
          })}
        </p>
        <ProgressBar
          value={progress?.bytes ?? null}
          max={progress?.total ?? 0}
          label={t.movingLabel}
          className={own.progress}
        />
      </Notice>
    );
  }

  const text =
    risk.kind === 'cloud'
      ? t.cloud({ cloud: risk.cloud ?? 'other' })
      : risk.kind === 'network'
        ? t.network
        : t.readOnly;
  const canKeep = risk.kind !== 'readOnly' && !risk.kept;
  return (
    <Notice
      tone={risk.kind === 'readOnly' ? 'danger' : 'warning'}
      actions={
        <>
          <Button
            size="small"
            variant="primary"
            aria-label={t.moveLabel}
            disabled={keep.pending}
            onClick={() => {
              void move.run();
            }}
          >
            {t.move}
          </Button>
          {canKeep && (
            <Button
              size="small"
              disabled={keep.pending}
              onClick={() => {
                void keep.run().then((done) => {
                  if (done === true) setPlace({ ...place, risk: { ...risk, kept: true } });
                });
              }}
            >
              {t.keep}
            </Button>
          )}
        </>
      }
    >
      <p>{text}</p>
      {move.error !== null && <p>{move.error}</p>}
      {keep.error !== null && <p>{keep.error}</p>}
    </Notice>
  );
}
