import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Notice } from '../../components/Notice';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModsWorldPlan } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { Dialog } from '../../components/Dialog';
import styles from './Mods.module.css';
import { enqueueContent, whenContentOver } from '../downloads/contentJobs';

const metered = strings.metered;
const MIB = 1024 * 1024;

export interface WorldTarget {
  instance: InstanceSummary;
  versionId: string;
  title: string;
}

type Stage =
  | { step: 'planning' }
  | { step: 'plan'; plan: ModsWorldPlan | null }
  | { step: 'queueing'; plan: ModsWorldPlan };

/**
 * Adding a map from the catalog to an installation: it becomes a new world
 * beside the player's, never over one. Install queues it in "Downloads" and
 * closes; `onDone` hears once it is in.
 */
export function WorldDialog({
  target,
  onClose,
  onDone,
}: {
  target: WorldTarget;
  onClose: () => void;
  onDone: () => void;
}) {
  const t = strings.mods.world;
  const add = strings.mods.add;
  const { instance } = target;
  const [stage, setStage] = useState<Stage>({ step: 'planning' });
  const [error, setError] = useState<string | null>(null);
  const payload = { instanceId: instance.id, version: target.versionId };

  useEffect(() => {
    ipc
      .modsWorldPlan(payload)
      .then((plan) => {
        setStage({ step: 'plan', plan });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'plan', plan: null });
      });
    // Planned once on open.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const install = (plan: ModsWorldPlan) => {
    setError(null);
    setStage({ step: 'queueing', plan });
    enqueueContent(instance.id, target.title, { kind: 'world', version: target.versionId })
      .then((job) => {
        onClose();
        void whenContentOver(job).then((last) => {
          if (last?.state === 'done') onDone();
        });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'plan', plan });
      });
  };

  const close = () => {
    if (stage.step === 'queueing') return;
    onClose();
  };

  const plan = stage.step === 'plan' || stage.step === 'queueing' ? stage.plan : null;

  return (
    <Dialog title={t.title({ title: target.title, name: instance.displayName })} onClose={close}>
      {stage.step === 'planning' && <p role="status">{add.planning}</p>}

      {plan !== null && (
        <>
          <p>{t.becomes({ world: plan.name, size: formatBytes(plan.size) })}</p>
          {!plan.kept && <p className={styles.muted}>{t.fetchingHint}</p>}
          {plan.approval !== null && (
            <Notice tone="warning">
              <p>
                <strong>{metered.approvalTitle({ size: formatBytes(plan.approval.bytes) })}</strong>
              </p>
              <p>
                {plan.approval.reason === 'over_limit'
                  ? metered.approvalOverLimit({
                      size: formatBytes(plan.approval.bytes),
                      used: formatBytes(plan.approval.monthBytes),
                      limit: formatBytes(plan.approval.monthlyLimitMib * MIB),
                    })
                  : metered.approvalLarge({
                      files: plan.approval.files,
                      size: formatBytes(plan.approval.bytes),
                    })}
              </p>
            </Notice>
          )}
        </>
      )}

      {error !== null && <Notice tone="danger">{error}</Notice>}

      <div className={forms.actions}>
        <Button
          variant="primary"
          disabled={plan === null}
          aria-disabled={stage.step === 'queueing' || undefined}
          onClick={() => {
            if (plan !== null && stage.step !== 'queueing') install(plan);
          }}
        >
          {t.install}
        </Button>
        <Button onClick={onClose}>{add.cancel}</Button>
      </div>
    </Dialog>
  );
}
