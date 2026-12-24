import { Loading } from '../../components/Loading';
import { useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { Button } from '../../components/Button';
import { Field } from '../../components/Field';
import { Notice } from '../../components/Notice';
import { StatusBadge } from '../../components/StatusBadge';
import forms from '../../components/forms.module.css';
import type { InstanceSummary, ModsKind, ModsPlan } from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { describeIpcError, ipc } from '../../lib/ipc';
import { appStore } from '../../lib/store';
import { strings } from '../../lib/strings';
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

/** The run of this installation's game while it plays: nothing installs beside it. */
function runningGame(instanceId: string): string | null {
  const state = appStore.getState();
  const run = state.status === 'ready' ? state.snapshot.currentRun : null;
  return run !== null && run.kind === 'game' && run.instanceId === instanceId ? run.runId : null;
}

/** The game holds its installation a moment longer than its run lasts. */
function heldByGame(instanceId: string): boolean {
  const state = appStore.getState();
  const active = state.status === 'ready' ? state.snapshot.activeOperation : null;
  return (
    runningGame(instanceId) !== null ||
    (active !== null && active.kind === 'launch' && active.instanceId === instanceId)
  );
}

/** How long the game has to save and close before the dialog offers to stop it at once. */
const CLOSE_MS = 20_000;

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

  const playing = useSyncExternalStore(appStore.subscribe, () => runningGame(instance.id));
  const held = useSyncExternalStore(appStore.subscribe, () => heldByGame(instance.id));
  // "Close game and install": the plan that goes in once the game is closed.
  const [closing, setClosing] = useState<{ plan: ModsPlan; run: string } | null>(null);
  // This run did not close with a save: stopping it at once loses what is not saved.
  const [unsaved, setUnsaved] = useState<{ run: string; why: 'ask' | 'overdue' } | null>(null);
  // Counts the tries to close the game: a late answer to an earlier one is dropped.
  const closeTry = useRef(0);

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

  const install = (ready: ModsPlan) => {
    closeTry.current += 1;
    setError(null);
    setClosing(null);
    setUnsaved(null);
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

  const closeAndInstall = (ready: ModsPlan, how: 'save' | 'now') => {
    if (playing === null) {
      install(ready);
      return;
    }
    setError(null);
    setUnsaved(null);
    setClosing({ plan: ready, run: playing });
    closeTry.current += 1;
    const mine = closeTry.current;
    ipc
      .stopGame(playing, how)
      .then((answer) => {
        if (answer !== 'ask' || mine !== closeTry.current) return;
        setClosing(null);
        setUnsaved({ run: playing, why: 'ask' });
      })
      .catch((e: unknown) => {
        if (mine !== closeTry.current) return;
        setClosing(null);
        setError(describeIpcError(e));
      });
  };
  const installNow = useRef(install);
  useEffect(() => {
    installNow.current = install;
  });
  useEffect(() => {
    if (closing === null) return;
    if (!held) {
      installNow.current(closing.plan);
      return;
    }
    const timer = window.setTimeout(() => {
      setClosing(null);
      setUnsaved({ run: closing.run, why: 'overdue' });
    }, CLOSE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [closing, held]);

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
      sheet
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
          playing={(playing !== null || closing !== null) && !isLauncherModPlan(stage.plan)}
          closing={closing !== null}
          unsaved={unsaved !== null && unsaved.run === playing ? unsaved.why : null}
          onCloseGame={(how) => {
            closeAndInstall(stage.plan, how);
          }}
          error={error}
          onInstall={() => {
            install(stage.plan);
          }}
          onInstead={(version) => {
            closeTry.current += 1;
            setClosing(null);
            setUnsaved(null);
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
        <Button onClick={onClose}>{t.cancel}</Button>
      </div>
    </>
  );
}
