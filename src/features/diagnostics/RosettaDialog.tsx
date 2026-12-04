import { useId, useState } from 'react';
import { Button } from '../../components/Button';
import { Dialog } from '../../components/Dialog';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import type { AppSnapshot, InstanceSummary } from '../../lib/contracts';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCommand } from '../../lib/useCommand';
import styles from './RosettaDialog.module.css';
import {
  closeManualRosetta,
  dismissRosetta,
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
  if (
    latestOp !== undefined &&
    latestOp.outcome === 'failed' &&
    isRosettaRequired(latestOp.error)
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

function RosettaModal({
  trigger,
  onClose,
}: {
  trigger: RosettaTrigger | null;
  onClose: () => void;
}) {
  const t = strings.rosetta;
  const bodyId = useId();
  const [copied, setCopied] = useState<'yes' | 'failed' | null>(null);
  const [terminalError, setTerminalError] = useState<string | null>(null);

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

  const copyCommand = () => {
    void navigator.clipboard.writeText(ROSETTA_COMMAND).then(
      () => {
        setCopied('yes');
      },
      () => {
        setCopied('failed');
      },
    );
  };

  const openTerminal = () => {
    setTerminalError(null);
    ipc.openMacosTerminal().catch((reason: unknown) => {
      setTerminalError(describeIpcError(reason));
    });
  };

  const version = trigger?.instance?.versionId ?? null;
  const canRetry = trigger?.instance !== null && trigger?.instance !== undefined;

  return (
    // Opens automatically on error: focus the dialog container so a stray Enter never
    // triggers Terminal or a retry accidentally.
    <Dialog
      title={t.title}
      describedBy={bodyId}
      initialFocus="dialog"
      closable={!retry.pending}
      onClose={onClose}
    >
      <p id={bodyId} className={styles.lead}>
        {version === null ? t.lead : t.leadVersion({ version })}
      </p>

      <ol className={styles.steps}>
        <li className={styles.step}>
          <span className={styles.stepNumber} aria-hidden="true">
            1
          </span>
          <div className={styles.stepBody}>
            <p className={styles.stepText}>{t.stepOpen}</p>
          </div>
        </li>

        <li className={styles.step}>
          <span className={styles.stepNumber} aria-hidden="true">
            2
          </span>
          <div className={styles.stepBody}>
            <p className={styles.stepText}>{t.stepRun}</p>
            <div className={styles.commandBox} role="group" aria-label={t.commandLabel}>
              <div className={styles.commandLine} dir="ltr">
                <span className={styles.prompt} aria-hidden="true">
                  $
                </span>
                <code className={styles.command}>{ROSETTA_COMMAND}</code>
              </div>
              <Button size="small" className={styles.copyButton} onClick={copyCommand}>
                <Icon name={copied === 'yes' ? 'check' : 'copy'} size={14} />
                {copied === 'yes' ? t.copied : t.copy}
              </Button>
            </div>
            {copied === 'failed' && <Notice tone="warning">{t.copyFailed}</Notice>}
          </div>
        </li>

        <li className={styles.step}>
          <span className={styles.stepNumber} aria-hidden="true">
            3
          </span>
          <div className={styles.stepBody}>
            <p className={styles.stepText}>{t.stepRetry}</p>
          </div>
        </li>
      </ol>

      {terminalError !== null && <Notice tone="danger">{terminalError}</Notice>}
      {retry.error !== null && <Notice tone="danger">{retry.error}</Notice>}

      <div className={styles.actions}>
        <Button variant="primary" size="small" onClick={openTerminal}>
          <Icon name="console" size={16} />
          {t.openTerminal}
        </Button>
        {canRetry && (
          <Button
            size="small"
            disabled={retry.pending}
            onClick={() => {
              void retry.run();
            }}
          >
            <Icon name="refresh" size={16} />
            {t.tryAgain}
          </Button>
        )}
        <span className={styles.spacer} aria-hidden="true" />
        <Button variant="ghost" size="small" disabled={retry.pending} onClick={onClose}>
          {t.close}
        </Button>
      </div>
    </Dialog>
  );
}
