import { Loading } from '../../components/Loading';
import { useEffect, useState } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { StatusBadge } from '../../components/StatusBadge';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModsKind, ModsPlan } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { strings } from '../../lib/strings';
import { useCloseGame } from '../../lib/useCloseGame';
import { Dialog } from '../../components/Dialog';
import styles from './Mods.module.css';
import { Problems } from './Problems';
import { isLauncherMod } from './helpers';
import { markStep } from '../../lib/onboarding';
import { enqueueContent, whenContentOver } from '../downloads/contentJobs';

const metered = strings.metered;
const MIB = 1024 * 1024;

export interface AddTarget {
  instance: InstanceSummary;
  versionId: string;
  title: string;
  kind: ModsKind;
  /** A file of the player's this replaces (an update). */
  replaces: string | null;
  /** The world of a data pack being updated. */
  world: string | null;
}

type Stage =
  | { step: 'world' }
  | { step: 'planning' }
  | { step: 'plan'; plan: ModsPlan }
  | { step: 'queueing'; plan: ModsPlan };

/**
 * What adding a version to an installation brings (the mods it needs, what is in the
 * way). Install queues it in "Downloads" and closes; `onQueued` hears
 * whether it went in once the queue is through with it, and `onDone` hears once it is in.
 */
export function AddDialog({
  target,
  onClose,
  onDone,
  onQueued,
  initialFocus,
}: {
  target: AddTarget;
  onClose: () => void;
  onDone?: () => void;
  onQueued?: (over: Promise<boolean>) => void;
  /** `dialog`: no control takes the focus, for a window that opens by itself. */
  initialFocus?: 'dialog' | undefined;
}) {
  const t = strings.mods.add;
  const { instance } = target;
  const datapack = target.kind === 'datapack';
  // An update of a data pack knows its world already.
  const choosing = datapack && target.world === null;
  const [worlds, setWorlds] = useState<string[] | null>(null);
  const [world, setWorld] = useState(target.world ?? '');
  const [stage, setStage] = useState<Stage>(choosing ? { step: 'world' } : { step: 'planning' });
  const [error, setError] = useState<string | null>(null);
  // Another version of the project, when the plan offers one that runs here.
  const [versionId, setVersionId] = useState(target.versionId);

  useEffect(() => {
    if (!choosing) return;
    void ipc
      .modsContent(instance.id)
      .then((view) => {
        setWorlds(view.worlds);
        setWorld(view.worlds[0] ?? '');
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      });
  }, [choosing, instance.id]);

  const payloadFor = (version: string) => ({
    instanceId: instance.id,
    version,
    world: datapack ? world : null,
    replaces: target.replaces,
  });

  // State changes only when the answer comes.
  const requestPlan = (version = versionId) => {
    ipc
      .modsPlan(payloadFor(version))
      .then((found) => {
        setStage({ step: 'plan', plan: launcherModPlan(found, instance.launcherSkins) });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage(choosing ? { step: 'world' } : { step: 'plan', plan: emptyPlan });
      });
  };

  const plan = (version = versionId) => {
    setError(null);
    setStage({ step: 'planning' });
    requestPlan(version);
  };

  useEffect(() => {
    if (!choosing) requestPlan();
    // Planned once on open; a data pack waits for its world.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // "Close game and install": the plan goes in once the game is closed.
  const game = useCloseGame({
    instanceId: instance.id,
    onClosed: () => {
      if (stage.step === 'plan') install(stage.plan);
    },
    onError: (e) => {
      setError(describeIpcError(e));
    },
  });
  const install = (ready: ModsPlan) => {
    game.forget();
    setError(null);
    setStage({ step: 'queueing', plan: ready });
    // The launcher's own skins mod is the installation's "Launcher skins":
    // installing it turns that on, and the launcher puts the jar in at the next start.
    if (isLauncherModPlan(ready)) {
      ipc
        .updateInstanceSettings({
          instanceId: instance.id,
          maxHeapMib: instance.maxHeapMib,
          resolution: instance.resolution,
          launcherSkins: true,
        })
        .then(() => {
          onClose();
          markStep('mod');
          onDone?.();
        })
        .catch((e: unknown) => {
          setError(describeIpcError(e));
          setStage({ step: 'plan', plan: ready });
        });
      return;
    }
    const payload = payloadFor(versionId);
    enqueueContent(instance.id, target.title, {
      kind: 'mods',
      version: payload.version,
      world: payload.world,
      replaces: payload.replaces,
    })
      .then((job) => {
        const over = whenContentOver(job).then((last) => last?.state === 'done');
        onQueued?.(over);
        onClose();
        void over.then((done) => {
          if (!done) return;
          markStep('mod');
          onDone?.();
        });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'plan', plan: ready });
      });
  };

  const close = () => {
    if (stage.step === 'queueing') return;
    onClose();
  };

  return (
    <Dialog
      title={t.title({ title: target.title, name: instance.displayName })}
      onClose={close}
      initialFocus={initialFocus}
      wide
    >
      {stage.step === 'world' && (
        <>
          {worlds === null ? (
            error === null && <Loading label={strings.mods.loading} />
          ) : worlds.length === 0 ? (
            <Notice tone="warning">{t.noWorlds}</Notice>
          ) : (
            <Field label={t.world} hint={t.worldHint}>
              {(props) => (
                <select
                  {...props}
                  className={forms.select}
                  value={world}
                  onChange={(event) => {
                    setWorld(event.target.value);
                  }}
                >
                  {worlds.map((w) => (
                    <option key={w} value={w}>
                      {w}
                    </option>
                  ))}
                </select>
              )}
            </Field>
          )}
          {error !== null && <Notice tone="danger">{error}</Notice>}
          <div className={forms.actions}>
            <Button
              variant="primary"
              disabled={world === ''}
              onClick={() => {
                plan();
              }}
            >
              {t.next}
            </Button>
            <Button onClick={onClose}>{t.cancel}</Button>
          </div>
        </>
      )}

      {stage.step === 'planning' && <p role="status">{t.planning}</p>}

      {(stage.step === 'plan' || stage.step === 'queueing') && (
        <PlanView
          plan={stage.plan}
          queueing={stage.step === 'queueing'}
          playing={(game.playing || game.closing) && !isLauncherModPlan(stage.plan)}
          closing={game.closing}
          unsaved={game.unsaved}
          onCloseGame={(how) => {
            setError(null);
            game.close(how);
          }}
          onWait={() => {
            setError(null);
            game.wait();
          }}
          error={error}
          onInstall={() => {
            install(stage.plan);
          }}
          onInstead={(version) => {
            game.forget();
            setVersionId(version);
            plan(version);
          }}
          onClose={onClose}
        />
      )}
    </Dialog>
  );
}

/** A plan for the launcher's own skins mod: its jar alone, asked for by the player. */
function isLauncherModPlan(plan: ModsPlan): boolean {
  return plan.items.length === 1 && plan.items.every((i) => isLauncherMod(i.fileName));
}

/**
 * The plan for the launcher's own skins mod as the switch sees it: nothing to
 * fetch or in the way, and there already when "Launcher skins" is on.
 */
function launcherModPlan(plan: ModsPlan, on: boolean): ModsPlan {
  const root = plan.items.find((i) => !i.dependency);
  if (root === undefined || !isLauncherMod(root.fileName)) return plan;
  return {
    ...plan,
    items: [{ ...root, kept: true, present: on, replaces: null }],
    conflicts: plan.conflicts.filter((c) => !isLauncherMod(c.path.split('/').pop() ?? '')),
    totalBytes: 0,
    approval: null,
    turnOn: [],
  };
}

const emptyPlan: ModsPlan = {
  items: [],
  missing: [],
  conflicts: [],
  misfit: null,
  totalBytes: 0,
  approval: null,
  turnOn: [],
  problems: [],
  instead: null,
};

function PlanView({
  plan,
  queueing,
  playing,
  closing,
  unsaved,
  onCloseGame,
  onWait,
  error,
  onInstall,
  onInstead,
  onClose,
}: {
  plan: ModsPlan;
  queueing: boolean;
  playing: boolean;
  closing: boolean;
  unsaved: 'ask' | 'overdue' | null;
  onCloseGame: (how: 'save' | 'now') => void;
  onWait: () => void;
  error: string | null;
  onInstall: () => void;
  onInstead: (version: string) => void;
  onClose: () => void;
}) {
  const t = strings.mods.add;
  const ready = plan.items.length > 0 && plan.missing.length === 0 && plan.conflicts.length === 0;
  const needed = plan.items.some((i) => !i.present) || plan.turnOn.length > 0;
  const fetching = plan.items.some((i) => !i.kept && !i.present);
  return (
    <>
      {plan.misfit !== null && <Notice tone="warning">{t.misfit[plan.misfit]}</Notice>}
      {plan.instead !== null && !queueing && !closing && (
        <Notice tone="info">
          <p>{t.instead({ number: plan.instead.number })}</p>
          <Button
            onClick={() => {
              if (plan.instead !== null) onInstead(plan.instead.versionId);
            }}
          >
            {t.takeInstead({ number: plan.instead.number })}
          </Button>
        </Notice>
      )}
      {plan.items.length > 0 && (
        <ul className={styles.planList}>
          {plan.items.map((item) => (
            <li key={item.versionId} className={styles.planItem}>
              <span className={styles.cardTitle}>
                <bdi>{item.title || item.fileName}</bdi>
                <span className={styles.muted}>
                  <bdi>{item.number}</bdi>
                </span>
                {item.dependency && <StatusBadge tone="neutral" label={t.needed} />}
                {item.present && <StatusBadge tone="success" label={t.present} />}
                {!item.kept && !item.present && <StatusBadge tone="warning" label={t.fromSource} />}
              </span>
              <span className={styles.muted}>
                <bdi dir="ltr">{item.path}</bdi>
                {!item.present && ` · ${formatBytes(item.size)}`}
                {item.replaces !== null && item.replaces !== item.path && (
                  <>
                    {' · '}
                    {t.replaces({ file: item.replaces })}
                  </>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
      {plan.turnOn.length > 0 && (
        <p className={styles.muted}>
          {t.turnOn({ names: plan.turnOn.map((o) => o.title).join(', ') })}
        </p>
      )}
      {plan.missing.length > 0 && (
        <Notice tone="danger">
          <p>{t.missing}</p>
          <ul>
            {plan.missing.map((m, index) => (
              <li key={m.projectId ?? index}>{m.title ?? t.unknownProject}</li>
            ))}
          </ul>
        </Notice>
      )}
      {plan.conflicts.length > 0 && (
        <Notice tone="danger">
          <ul>
            {plan.conflicts.map((c) => (
              <li key={c.path}>
                {c.reason === 'incompatible'
                  ? t.incompatible({ title: c.title ?? c.path })
                  : c.reason === 'held'
                    ? t.held({ title: c.title ?? c.path })
                    : t.nameTaken({ file: c.path })}
              </li>
            ))}
          </ul>
        </Notice>
      )}
      <Problems problems={plan.problems} />
      {ready && needed && (
        <p className={styles.muted}>
          {t.total({ size: formatBytes(plan.totalBytes) })}
          {fetching && ` ${t.fetchingHint}`}
        </p>
      )}
      {ready && !needed && <p className={styles.muted}>{t.nothingToDo}</p>}
      {ready && needed && plan.approval !== null && (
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
      {playing && ready && needed && (
        <Notice tone={unsaved === null ? 'info' : 'warning'}>
          {unsaved === null
            ? t.gameRunning
            : unsaved === 'ask'
              ? strings.runs.stopWarning
              : strings.runs.stopOverdue}
        </Notice>
      )}
      {error !== null && <Notice tone="danger">{error}</Notice>}
      <div className={forms.actions}>
        {playing && ready && needed ? (
          <Button
            variant={unsaved === null ? 'primary' : 'danger'}
            aria-disabled={closing || undefined}
            aria-busy={closing || undefined}
            onClick={() => {
              if (!closing) onCloseGame(unsaved === null ? 'save' : 'now');
            }}
          >
            {closing ? t.closing : unsaved === null ? t.closeAndInstall : strings.runs.stopConfirm}
          </Button>
        ) : (
          <Button
            variant="primary"
            disabled={!ready || !needed}
            aria-disabled={queueing || undefined}
            onClick={() => {
              if (!queueing) onInstall();
            }}
          >
            {t.install}
          </Button>
        )}
        {playing && ready && needed && unsaved === 'overdue' ? (
          <Button onClick={onWait}>{strings.runs.keepWaiting}</Button>
        ) : (
          <Button onClick={onClose}>{t.cancel}</Button>
        )}
      </div>
    </>
  );
}
