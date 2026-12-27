import { useEffect, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { ProgressBar } from '../../components/ProgressBar';
import { Dot, type DotTone } from '../../components/StateDot';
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
          <Button onClick={onClose}>{t.cancel}</Button>
          <Button
            type="submit"
            variant="primary"
            aria-disabled={busy || selected === '' || undefined}
          >
            {busy ? h.starting : hosted ? h.stopAndStart : h.start}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function handoffTone(phase: WorldsHandoffPhase | null): DotTone {
  if (phase === 'done') return 'success';
  if (phase === 'failed') return 'warning';
  return 'busy';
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
  const tone = handoffTone(phase);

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

  let title: string;
  if (isSource) {
    title =
      summary !== null
        ? h.sourceTitle({ nick: isolate(summary.targetNick) })
        : h.sourceTitleUnknown;
  } else {
    title =
      summary !== null
        ? h.targetTitle({ nick: isolate(summary.sourceNick) })
        : h.targetTitleUnknown;
  }

  let hint: string | null = null;
  if (phase !== null) {
    hint = h.phases[phase];
  } else if (isSource && summary !== null) {
    hint = summary.state === 'accepted' ? h.phases.sending : h.phases.waiting;
  } else if (isTarget && summary !== null) {
    hint = h.offerMeta({
      size: formatBytes(summary.totalBytes),
      files: summary.fileCount,
    });
  }

  const showProgress =
    local !== null &&
    (phase === 'sending' || phase === 'receiving' || phase === 'committing') &&
    totalBytes > 0;

  const bandClass = [
    styles.band,
    tone === 'success' && styles.bandSuccess,
    tone === 'warning' && styles.bandWarning,
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <section className={bandClass} aria-label={h.title}>
      <div className={styles.bandRow}>
        <Dot tone={tone} />
        <div className={styles.bandText}>
          <p className={styles.bandTitle}>{title}</p>
          {hint !== null && (
            <p role="status" className={styles.bandHint}>
              {hint}
            </p>
          )}
          {isTarget && local === null && summary !== null && !phone && (
            <p className={styles.bandHint}>{h.offerHint}</p>
          )}
          {isTarget && local === null && phone && <p className={styles.bandHint}>{h.phoneOnly}</p>}
          {showProgress && (
            <div className={styles.bandProgress}>
              <ProgressBar value={doneBytes} max={totalBytes} label={h.phases[phase]} />
              <p className={styles.bandHint}>
                {h.progress({
                  done: formatBytes(doneBytes),
                  total: formatBytes(totalBytes),
                  files: doneFiles,
                  totalFiles,
                })}
              </p>
            </div>
          )}
        </div>
        <div className={styles.bandActions}>
          {offered && !phone && (
            <Button
              size="small"
              variant="primary"
              aria-disabled={busy !== null || undefined}
              onClick={accept}
            >
              {busy === 'accept' ? h.accepting : h.accept}
            </Button>
          )}
          {handoffId !== null &&
            (offered || (!finished && !committing && (inFlight || summary !== null))) && (
              <Button size="small" aria-disabled={busy === 'cancel' || undefined} onClick={cancel}>
                {offered ? h.decline : t.cancel}
              </Button>
            )}
        </div>
        {phase === 'done' && (
          <div className={styles.bandWide}>
            <Notice tone="info">{isTarget ? h.doneTarget : h.doneSource}</Notice>
          </div>
        )}
        {phase === 'failed' && (
          <div className={styles.bandWide}>
            <Notice tone="danger">
              {local?.error == null
                ? h.failed
                : local.error === 'expired'
                  ? h.expired
                  : failedText(local.error)}
            </Notice>
          </div>
        )}
        {error !== null && (
          <div className={styles.bandWide}>
            <Notice tone="danger">{error}</Notice>
          </div>
        )}
      </div>
    </section>
  );
}
