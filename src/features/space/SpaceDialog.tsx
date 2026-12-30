// "Not enough space": how much is needed and free, and the ways to make room,
// each with what it frees: the launcher's own unused files, backups of deleted
// installations, another disk, the Recycle Bin, the system's own cleaning.
import { useCallback, useEffect, useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import dialog from '../../components/Dialog.module.css';
import { InstanceTile } from '../../components/InstanceTile';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import type { SpaceView, UpdateSpace } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc, onDataMoveProgress } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import type { InstallIconKey } from '../instances/icons/art';
import { onPhone } from '../instances/onPhone';
import styles from './Space.module.css';
import { type SpaceAsk, useSpace } from './spaceStore';

/** Less than this is not worth a row. */
const WORTH = 50 * 1024 * 1024;

interface Row {
  key: string;
  art: InstallIconKey;
  title: string;
  text: string;
  button: string;
  primary?: boolean;
  busy?: boolean;
  run: () => void;
}

/** The first line: what is needed and what is free, where. */
function lead(
  ask: SpaceAsk,
  need: number | null,
  free: number | null,
  disk: string | null,
): string {
  const t = strings.space;
  const where = onPhone() ? 'phone' : (disk ?? 'none');
  if (free === null) return t.leadUnknown;
  const values = { free: formatBytes(free), where, disk: disk ?? '' };
  if (need === null) return t.leadFree(values);
  if (ask.update !== undefined) return t.leadUpdate({ ...values, need: formatBytes(need) });
  if (ask.name !== null) return t.leadNamed({ ...values, need: formatBytes(need), name: ask.name });
  return t.lead({ ...values, need: formatBytes(need) });
}

/**
 * Numbers the questions about the disk in the order they were asked, so an answer that
 * comes after a newer one of its kind is not shown.
 */
function inOrder() {
  let asked = 0;
  const shown = { view: 0, free: 0, update: 0 };
  return {
    ask: () => ++asked,
    newest: (kind: keyof typeof shown, n: number) => {
      if (n < shown[kind]) return false;
      shown[kind] = n;
      return true;
    },
  };
}

export function SpaceDialog({
  ask,
  onClose,
  onOpenBackups,
}: {
  ask: SpaceAsk;
  onClose: () => void;
  onOpenBackups: () => void;
}) {
  const t = strings.space;
  const leadId = useId();
  // The promise to go on by itself holds only while something really waits for room.
  const { waiting } = useSpace();
  const [view, setView] = useState<SpaceView | null>(null);
  // The free space last told, by whichever question was asked last.
  const [freeNow, setFree] = useState<number | null>(null);
  // What an update waits for: with one disk cleared, another may still be short. None
  // once there is room.
  const [update, setUpdate] = useState<UpdateSpace | null>(ask.update ?? null);
  const [asked, setAsked] = useState(ask);
  if (asked !== ask) {
    // Another question came while the window is open.
    setAsked(ask);
    setUpdate(ask.update ?? null);
  }
  const [copies, setCopies] = useState<{ bytes: number; count: number } | null>(null);
  const [freed, setFreed] = useState<number | null>(null);
  const [moving, setMoving] = useState<{ bytes: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const phone = onPhone();

  const sweep = useCommand((requestId: string) => ipc.spaceSweep(ask.need, requestId));
  const move = useCommand((requestId: string, mount: string) =>
    ipc.spaceMoveToDisk(mount, requestId),
  );
  const bin = useCommand((requestId: string) => ipc.spaceEmptyBin(requestId));

  const [answers] = useState(inOrder);
  const look = useCallback(
    (opened: boolean) => {
      const n = answers.ask();
      const show = (seen: SpaceView | null) => {
        if (!answers.newest('view', n)) return;
        setView(seen);
        if (seen !== null && seen.free !== null && answers.newest('free', n)) setFree(seen.free);
      };
      ipc.spaceView(opened).then(show, () => {
        show(null);
      });
    },
    [answers],
  );

  useEffect(() => {
    look(true);
    // Only a line in the window: a failure leaves the row out.
    ipc.listBackups().then(
      (overview) => {
        setCopies({ bytes: overview.deletedTotalBytes, count: overview.deletedBytes.length });
      },
      () => undefined,
    );
    const stop = onDataMoveProgress(setMoving);
    // Another question came, or the window closed.
    let gone = false;
    // The free space moves while the player cleans elsewhere: the bar follows it.
    const timer = window.setInterval(() => {
      const n = answers.ask();
      if (ask.update === undefined) {
        ipc.spaceFree().then(
          (bytes) => {
            if (!gone && bytes !== null && answers.newest('free', n)) setFree(bytes);
          },
          () => undefined,
        );
        return;
      }
      ipc.updateSpace().then(
        (space) => {
          if (!gone && answers.newest('update', n)) setUpdate(space);
        },
        () => undefined,
      );
    }, 3000);
    return () => {
      gone = true;
      stop();
      window.clearInterval(timer);
    };
  }, [ask, answers, look]);

  // Room for an update on another disk: nothing of the launcher's data is there.
  const elsewhere = (update ?? ask.update)?.dataDisk === false;
  const need = update?.need ?? ask.need;
  const free =
    ask.update === undefined ? (freeNow ?? ask.free) : update === null ? need : update.free;
  const enough = need !== null && free !== null && free >= need;
  const rows: Row[] = [];
  if (!elsewhere && view !== null && view.spare.bytes >= WORTH) {
    rows.push({
      key: 'spare',
      art: 'bucket',
      title: t.spare.title({ size: formatBytes(view.spare.bytes) }),
      text: phone ? t.spare.short : t.spare.text,
      button: sweep.pending ? t.spare.clearing : t.spare.button,
      primary: true,
      busy: sweep.pending,
      run: () => {
        void sweep.run().then((swept) => {
          if (swept !== undefined) {
            setFreed(swept.bytes);
            look(false);
          }
        });
      },
    });
  }
  if (!elsewhere && copies !== null && copies.bytes >= WORTH) {
    rows.push({
      key: 'copies',
      art: 'chest',
      title: t.copies.title({ size: formatBytes(copies.bytes) }),
      text: t.copies.text({ count: copies.count }),
      button: t.copies.button,
      run: () => {
        onClose();
        onOpenBackups();
      },
    });
  }
  const disk = view?.disks[0];
  if (!phone && !elsewhere && disk !== undefined && (need === null || disk.free > need)) {
    rows.push({
      key: 'disk',
      art: 'ender_pearl',
      title: t.disk.title({ name: disk.name, free: formatBytes(disk.free) }),
      text: t.disk.text,
      button: t.disk.button,
      busy: move.pending,
      run: () => {
        void move.run(disk.mount);
      },
    });
  }
  if (!phone && view?.bin != null && view.bin >= WORTH) {
    rows.push({
      key: 'bin',
      art: 'lava_bucket',
      title: t.bin.title({ size: formatBytes(view.bin) }),
      text: t.bin.text,
      button: t.bin.button,
      busy: bin.pending,
      run: () => {
        void bin.run().then((done) => {
          if (done === true) look(false);
        });
      },
    });
  }
  if (view?.system === true) {
    rows.push({
      key: 'system',
      art: 'compass',
      title: phone ? t.system.phoneTitle : t.system.title,
      text: phone ? t.system.phoneText : t.system.text,
      button: t.system.button,
      run: () => {
        setError(null);
        ipc.spaceOpenSystem().catch((reason: unknown) => {
          setError(describeIpcError(reason));
        });
      },
    });
  }

  const busy = sweep.pending || move.pending || bin.pending;
  const failure = error ?? sweep.error ?? move.error ?? bin.error;
  return (
    <Dialog title={t.title} wide describedBy={leadId} onClose={onClose} closable={!move.pending}>
      <p id={leadId} className={styles.lead}>
        {freed !== null ? `${t.cleared({ size: formatBytes(freed) })} ` : ''}
        {enough
          ? t.enough
          : phone && need !== null && free !== null
            ? t.noticeNumbers({ need: formatBytes(need), free: formatBytes(free) })
            : lead(ask, need, free, update?.disk ?? view?.disk ?? null)}
      </p>
      {need !== null && free !== null && (
        <ProgressBar label={t.freeLabel} max={need} value={Math.min(free, need)} />
      )}
      {move.pending ? (
        <Notice tone="info" live={false}>
          <p>
            {strings.settings.dataPlace.moving({
              done: formatBytes(moving?.bytes ?? 0),
              total: moving === null ? '…' : formatBytes(moving.total),
            })}
          </p>
          <ProgressBar
            value={moving?.bytes ?? null}
            max={moving?.total ?? 0}
            label={strings.settings.dataPlace.movingLabel}
          />
        </Notice>
      ) : (
        <ul className={styles.rows}>
          {rows.map((row) => (
            <li key={row.key} className={styles.row}>
              <InstanceTile
                id={`space-${row.key}`}
                size={phone ? 40 : 56}
                look={{ kind: 'art', key: row.art, ground: null }}
              />
              <span className={styles.text}>
                <strong>{row.title}</strong>
                <span>{row.text}</span>
              </span>
              <Button
                size="small"
                variant={row.primary === true ? 'primary' : 'secondary'}
                className={styles.action}
                disabled={busy}
                aria-busy={row.busy === true || undefined}
                onClick={row.run}
              >
                {row.button}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {failure !== null && <Notice tone="danger">{failure}</Notice>}
      {waiting !== null && need !== null && !enough && (
        <p className={styles.lead}>
          {ask.update !== undefined
            ? phone
              ? t.waitsUpdatePhone
              : t.waitsUpdate
            : ask.retry !== undefined
              ? t.waitsOther
              : t.waits}
        </p>
      )}
      {!phone && (
        <div className={dialog.actions}>
          <Button size="small" onClick={onClose} disabled={move.pending}>
            {t.close}
          </Button>
        </div>
      )}
    </Dialog>
  );
}
