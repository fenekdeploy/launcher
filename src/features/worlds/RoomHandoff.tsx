import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type {
  LocalWorld,
  WorldsHandoffPhase,
  WorldsMember,
  WorldsRoom,
  WorldsState,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { onPhone } from '../instances/onPhone';
import { isolate } from '../mods/helpers';
import { BandPicture, BandRow, StateBand } from './StateBand';
import { failedText, worldsErrorText } from './useWorlds';
import styles from './Worlds.module.css';

const t = strings.worlds;
const h = strings.worlds.handoff;

/** Dialog for the current owner to pick another active room member and offer hosting handoff. */
export function HandoffDialog({
  room,
  members,
  initialTarget = null,
  hosted = false,
  onClose,
  onStarted,
}: {
  room: WorldsRoom;
  members: WorldsMember[];
  initialTarget?: string | null;
  hosted?: boolean;
  onClose: () => void;
  onStarted: () => void;
}) {
  const eligible = members.filter((m) => m.state === 'active' && m.role !== 'owner');
  const preferred =
    initialTarget !== null && eligible.some((m) => m.account === initialTarget)
      ? initialTarget
      : (eligible[0]?.account ?? '');
  const [target, setTarget] = useState(preferred);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const selected = eligible.some((m) => m.account === target)
    ? target
    : (eligible[0]?.account ?? '');

  const submit = () => {
    if (busy || selected === '') return;
    setBusy(true);
    setError(null);
    (hosted ? ipc.worldsStopHosting() : Promise.resolve())
      .then(() => ipc.worldsHandoffStart(room.id, selected))
      .then(() => {
        onStarted();
        onClose();
      })
      .catch((e: unknown) => {
        setError(worldsErrorText(e));
        setBusy(false);
      });
  };

  return (
    <Dialog title={h.title} onClose={onClose}>
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <p className={styles.muted}>{h.intro}</p>
        {eligible.length === 0 ? (
          <p className={styles.muted}>{h.noMembers}</p>
        ) : (
          <Field label={h.memberLabel}>
            {(props) => (
              <select
                {...props}
                className={forms.select}
                value={selected}
                disabled={busy}
                onChange={(e) => {
                  setTarget(e.target.value);
                }}
              >
                {eligible.map((member) => (
                  <option key={member.account} value={member.account}>
                    {member.nick}
                  </option>
                ))}
              </select>
            )}
          </Field>
        )}
        {hosted && <Notice tone="warning">{h.stopFirst}</Notice>}
        <Notice tone="info">{h.details}</Notice>
        {error !== null && <Notice tone="danger">{error}</Notice>}
        <div className={forms.actions}>
          <Button
            type="submit"
            variant="primary"
            aria-disabled={busy || selected === '' || undefined}
          >
            {busy ? h.starting : hosted ? h.stopAndStart : h.start}
          </Button>
          <Button onClick={onClose}>{t.cancel}</Button>
        </div>
      </form>
    </Dialog>
  );
}

/**
 * Active stopped-world host handoff banner on a room's page, visible only to the
 * source (owner) and the target member.
 */
export function HandoffBanner({
  room,
  me,
  state,
  onChanged,
  onAccepted,
}: {
  room: WorldsRoom;
  me: string | null;
  state: WorldsState;
  onChanged: () => void;
  onAccepted: (world: LocalWorld) => void;
}) {
  const [busy, setBusy] = useState<'accept' | 'cancel' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const cancelAsked = useRef(false);

  const summary = room.handoff ?? null;
  const kept = state.handoff?.room === room.id ? state.handoff : null;
  // A finished transfer of an earlier offer says nothing about a new one.
  const stale =
    kept !== null &&
    (kept.phase === 'done' || kept.phase === 'failed') &&
    summary !== null &&
    kept.handoffId !== summary.id;
  const local = stale ? null : kept;

  // Refresh the room page once when a local transfer finishes.
  const prevPhase = useRef<WorldsHandoffPhase | null>(local?.phase ?? null);
  useEffect(() => {
    const next = local?.phase ?? null;
    if (next === 'done' && prevPhase.current !== 'done') {
      onChanged();
    }
    prevPhase.current = next;
  }, [local?.phase, onChanged]);

  if (summary === null && local === null) return null;

  const matchesSource = summary !== null && me !== null && summary.sourceAccount === me;
  const matchesTarget = summary !== null && me !== null && summary.targetAccount === me;
  const isSource =
    local?.role === 'source' ||
    matchesSource ||
    (summary !== null && !matchesTarget && room.role === 'owner');
  const isTarget =
    local?.role === 'target' ||
    matchesTarget ||
    (summary !== null && !isSource && room.role !== 'owner');
  if (!isSource && !isTarget) return null;

  const handoffId = local?.handoffId ?? summary?.id ?? null;
  const phase: WorldsHandoffPhase | null = local?.phase ?? null;
  const inFlight =
    phase === 'preparing' || phase === 'waiting' || phase === 'sending' || phase === 'receiving';
  const committing = phase === 'committing';
  const finished = phase === 'done' || phase === 'failed';
  // An offer whose transfer failed here can be taken again or declined.
  const offered = isTarget && summary !== null && (local === null || phase === 'failed');
  const phone = onPhone();

  // A transfer being taken can be called off while it runs.
  const cancel = () => {
    if (busy === 'cancel' || handoffId === null) return;
    cancelAsked.current = true;
    setBusy('cancel');
    setError(null);
    ipc
      .worldsHandoffCancel(room.id, handoffId)
      .then(() => {
        onChanged();
      })
      .catch((e: unknown) => {
        cancelAsked.current = false;
        setError(worldsErrorText(e));
      })
      .finally(() => {
        setBusy((b) => (b === 'cancel' ? null : b));
      });
  };

  const accept = () => {
    if (busy !== null || summary === null) return;
    cancelAsked.current = false;
    setBusy('accept');
    setError(null);
    ipc
      .worldsHandoffAccept(room.id, summary.id)
      .then((world) => {
        onAccepted(world);
        onChanged();
      })
      .catch((e: unknown) => {
        // A transfer the player called off is no error to show.
        if (!cancelAsked.current) setError(worldsErrorText(e));
      })
      .finally(() => {
        setBusy((b) => (b === 'accept' ? null : b));
      });
  };

  const totalBytes = local?.totalBytes ?? summary?.totalBytes ?? 0;
  const doneBytes = local?.bytes ?? 0;
  const totalFiles = local?.totalFiles ?? summary?.fileCount ?? 0;
  const doneFiles = local?.files ?? 0;

  const name = isolate(room.name);
  const underway = phase ?? (isSource && summary?.state === 'accepted' ? 'sending' : null);
  const moving = underway === 'sending' || underway === 'receiving' || underway === 'committing';
  let title: string;
  let hint: string | undefined;
  if (phase === 'done') {
    title = isTarget ? h.taken({ room: name }) : h.handed({ room: name });
    hint = isTarget ? h.doneTarget : h.doneSource;
  } else if (phase === 'failed') {
    title = h.notDone({ room: name });
    hint =
      local?.error == null
        ? h.failed
        : local.error === 'expired'
          ? h.expired
          : failedText(local.error);
  } else if (isSource || summary === null) {
    title = isTarget ? h.receiving({ room: name }) : h.sending({ room: name });
    if (underway === 'preparing' || underway === 'committing') hint = h.phases[underway];
    else if (!moving && summary !== null)
      hint = h.waitingFor({ nick: isolate(summary.targetNick) });
  } else if (phase === null) {
    title = h.targetTitle({ nick: isolate(summary.sourceNick), room: name });
    hint = phone ? h.phoneOnly : h.offerShort;
  } else {
    title = h.receiving({ room: name });
    if (phase === 'preparing' || phase === 'committing') hint = h.phases[phase];
  }
  const showProgress = local !== null && moving && totalBytes > 0;
  const canCancel = offered || (!finished && !committing && (inFlight || summary !== null));

  return (
    <StateBand label={h.title}>
      <BandRow
        picture={<BandPicture room={room} />}
        warn={phase === 'failed'}
        title={title}
        tip={offered && !phone && phase === null ? h.offerHint : undefined}
        hint={hint}
        alert={phase === 'failed'}
        progress={
          finished || (phase === null && !moving)
            ? undefined
            : showProgress
              ? { value: doneBytes, max: totalBytes }
              : { value: null }
        }
        facts={
          showProgress
            ? h.progress({
                done: formatBytes(doneBytes),
                total: formatBytes(totalBytes),
                files: doneFiles,
                totalFiles,
              })
            : offered && phase === null
              ? h.offerMeta({ size: formatBytes(summary.totalBytes), files: summary.fileCount })
              : null
        }
        actions={
          <>
            {offered && !phone && (
              <Button
                size="small"
                variant="primary"
                aria-disabled={busy !== null || undefined}
                onClick={accept}
              >
                {busy === 'accept' ? h.accepting : phase === 'failed' ? h.acceptAgain : h.accept}
              </Button>
            )}
            {handoffId !== null && canCancel && (
              <Button size="small" aria-disabled={busy === 'cancel' || undefined} onClick={cancel}>
                {offered ? h.decline : t.cancel}
              </Button>
            )}
          </>
        }
      />
      {error !== null && (
        <div className={styles.bandWide}>
          <Notice tone="danger">{error}</Notice>
        </div>
      )}
    </StateBand>
  );
}
