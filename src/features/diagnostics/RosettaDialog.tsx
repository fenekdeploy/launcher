import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Loading, LoadingGrid } from '../../components/Loading';
import { Notice } from '../../components/Notice';
import type { AppSnapshot, InstanceSummary } from '../../lib/contracts';
import { ipc, saidAs } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './RosettaDialog.module.css';
import {
  closeManualRosetta,
  dismissRosetta,
  isRosettaCancelled,
  isRosettaRequired,
  ROSETTA_COMMAND,
  useRosettaDismissed,
  useRosettaManualOpen,
} from './rosettaStore';

interface RosettaTrigger {
  id: string;
  kind: 'install' | 'repair' | 'launch';
  instance: InstanceSummary | null;
}

/** Finds the latest failed install, repair, or launch blocked by missing Rosetta 2. */
function findRosettaTrigger(snapshot: AppSnapshot): RosettaTrigger | null {
  const candidates: Array<{ at: string; trigger: RosettaTrigger }> = [];

  const latestOp = snapshot.recentOperations[0];
  // A game started after the failure means the player has moved on from it.
  const movedOn = (at: string) =>
    snapshot.lastRun !== null && snapshot.lastRun.startedAt.localeCompare(at) > 0;
  if (
    latestOp !== undefined &&
    latestOp.outcome === 'failed' &&
    isRosettaRequired(latestOp.error) &&
    !movedOn(latestOp.finishedAt)
  ) {
    const instance =
      latestOp.instanceId === null
        ? null
        : (snapshot.instances.find((i) => i.id === latestOp.instanceId) ?? null);
    candidates.push({
      at: latestOp.finishedAt,
      trigger: {
        id: latestOp.operationId,
        kind: latestOp.kind === 'repair' ? 'repair' : 'install',
        instance,
      },
    });
  }

  const lastRun = snapshot.lastRun;
  if (lastRun !== null && lastRun.state === 'failed' && isRosettaRequired(lastRun.error)) {
    const instance =
      lastRun.instanceId === null
        ? null
        : (snapshot.instances.find((i) => i.id === lastRun.instanceId) ?? null);
    candidates.push({
      at: lastRun.endedAt ?? lastRun.startedAt,
      trigger: {
        id: lastRun.runId,
        kind: 'launch',
        instance,
      },
    });
  }

  candidates.sort((a, b) => b.at.localeCompare(a.at));
  return candidates[0]?.trigger ?? null;
}

/**
 * Guided setup dialog shown on Apple silicon when an older Minecraft version
 * (< 1.19) or Java 8 world server needs Apple's Rosetta 2 runtime.
 */
export function RosettaDialog({ snapshot }: { snapshot: AppSnapshot }) {
  const trigger = findRosettaTrigger(snapshot);
  const dismissed = useRosettaDismissed(trigger?.id ?? null);
  const manualOpen = useRosettaManualOpen();
  const busy = snapshot.activeOperation !== null || snapshot.currentRun !== null;

  const autoOpen = trigger !== null && !dismissed && !busy;
  if (!autoOpen && !manualOpen) return null;

  return (
    <RosettaModal
      key={trigger?.id ?? 'manual'}
      trigger={trigger}
      onClose={() => {
        if (trigger !== null) dismissRosetta(trigger.id);
        else closeManualRosetta();
      }}
    />
  );
}

/** Where the install stands: asked, running, or ended without Rosetta 2. */
type Phase = 'ask' | 'installing' | 'cancelled' | 'failed';

function RosettaModal({
  trigger,
  onClose,
}: {
  trigger: RosettaTrigger | null;
  onClose: () => void;
}) {
  const t = strings.rosetta;
  const bodyId = useId();
  const [phase, setPhase] = useState<Phase>('ask');

  // Once Rosetta 2 is there, what it blocked goes on by itself.
  const retry = useCommand(async (requestId: string) => {
    const instanceId = trigger?.instance?.id;
    if (trigger === null || instanceId === undefined) return;
    if (trigger.kind === 'install') {
      await ipc.installInstance(instanceId, requestId);
    } else if (trigger.kind === 'repair') {
      await ipc.repairInstance(instanceId, requestId);
    } else {
      await ipc.launchGame(instanceId, requestId);
    }
    onClose();
  });

  const install = () => {
    setPhase('installing');
    ipc.installRosetta().then(
      () => {
        if (trigger?.instance) void retry.run();
        else onClose();
      },
      (reason: unknown) => {
        saidAs(t.failed, reason);
        setPhase(isRosettaCancelled(reason) ? 'cancelled' : 'failed');
      },
    );
  };

  const busy = (phase === 'installing' && retry.error === null) || retry.pending;
  const version = trigger?.instance?.versionId ?? null;
  const name = trigger?.instance?.displayName ?? null;

  return (
    // Opens automatically on error: focus the dialog container so a stray Enter never
    // starts the install by accident.
    <Dialog
      title={t.title}
      describedBy={bodyId}
      initialFocus="dialog"
      closable={!busy}
      onClose={onClose}
      help={<p>{t.help({ command: ROSETTA_COMMAND })}</p>}
    >
      <div className={styles.intro}>
        <span className={styles.picture} aria-hidden="true">
          <Icon name="apple" size={28} />
        </span>
        <p id={bodyId} className={styles.lead}>
          {version === null ? t.lead : t.leadVersion({ version })}
        </p>
      </div>
      <p className={styles.password}>
        <Icon name="key" size={16} />
        <span>{t.password}</span>
      </p>

      {busy && (
        <Loading size="inline" label={name === null ? t.installingAlone : t.installing({ name })} />
      )}
      {phase === 'cancelled' && <Notice tone="warning">{t.cancelled}</Notice>}
      {phase === 'failed' && <Notice tone="danger">{t.failed}</Notice>}
      {retry.error !== null && <Notice tone="danger">{retry.error}</Notice>}

      <div className={styles.actions}>
        <span className={styles.spacer} aria-hidden="true" />
        <Button variant="ghost" size="small" disabled={busy} onClick={onClose}>
          {t.notNow}
        </Button>
        {retry.error === null ? (
          <Button variant="primary" size="small" disabled={busy} onClick={install}>
            {busy ? <LoadingGrid /> : <Icon name="downloads" size={16} />}
            {phase === 'ask' || phase === 'installing' ? t.install : t.tryAgain}
          </Button>
        ) : (
          <Button
            variant="primary"
            size="small"
            onClick={() => {
              void retry.run();
            }}
          >
            <Icon name="refresh" size={16} />
            {t.tryAgain}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
