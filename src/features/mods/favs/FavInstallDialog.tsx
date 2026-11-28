import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Notice } from '../../../components/Notice';
import { ProgressBar } from '../../../components/ProgressBar';
import forms from '../../../components/forms.module.css';
import type {
  FavCard,
  FavPick,
  FavPlan,
  FavPlanItem,
  FavReport,
  InstanceSummary,
} from '../../../lib/contracts';
import { formatBytes } from '../../../lib/format';
import { describeIpcError, ipc, onModsMoodProgress } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { withCopy } from '../../undo/copyGuard';
import { ProjectIcon } from '../CatalogTile';
import { targetOf } from './target';
import styles from './Favs.module.css';

const MIB = 1024 * 1024;

type Stage =
  | { step: 'planning' }
  | { step: 'plan'; plan: FavPlan }
  | { step: 'installing'; plan: FavPlan }
  | { step: 'done'; report: FavReport; undone: number | null };

/**
 * "Install the fitting ones": what each fitting project of the folder brings, what
 * it needs and what will not go in, then one queue for all of it through the usual
 * checks; at the end, what went in can be taken out again.
 */
export function FavInstallDialog({
  instance,
  cards,
  unfit,
  onClose,
  onDone,
  title,
  autoStart = false,
  after,
}: {
  instance: InstanceSummary;
  cards: FavCard[];
  /** The folder's projects with no version for the installation. */
  unfit: FavCard[];
  onClose: () => void;
  onDone: () => void;
  /** The dialog's title, when not "Install in …". */
  title?: string;
  /** Starts at once when the plan needs no question (a new installation from a folder). */
  autoStart?: boolean;
  /** More actions once it went in. */
  after?: ReactNode;
}) {
  const t = strings.mods.favs;
  const metered = strings.metered;
  const [picks] = useState<FavPick[]>(() =>
    cards.flatMap((card) =>
      card.fit === null
        ? []
        : [{ projectId: card.id, versionId: card.fit.versionId, title: card.title || card.slug }],
    ),
  );
  const [stage, setStage] = useState<Stage>({ step: 'planning' });
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<{ done: number; total: number } | null>(null);
  const [undoing, setUndoing] = useState(false);
  const started = useRef(false);
  const start = useRef<(plan: FavPlan) => void>(() => undefined);

  useEffect(() => {
    let live = true;
    ipc
      .modsFavPlan(instance.id, picks)
      .then((plan) => {
        if (!live) return;
        // A new installation from a folder goes on by itself, unless a metered
        // connection asks first or nothing goes in.
        if (autoStart && !started.current && plan.approval === null && plan.items.length > 0) {
          started.current = true;
          start.current(plan);
          return;
        }
        setStage({ step: 'plan', plan });
      })
      .catch((e: unknown) => {
        if (!live) return;
        setError(describeIpcError(e));
        setStage({
          step: 'plan',
          plan: { items: [], needed: [], refused: [], totalBytes: 0, approval: null },
        });
      });
    return () => {
      live = false;
    };
    // Once for the installation: `autoStart` is fixed when the dialog opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [instance.id, picks]);

  useEffect(
    () =>
      onModsMoodProgress((p) => {
        if (p.instanceId === instance.id) setDone({ done: p.done, total: p.total });
      }),
    [instance.id],
  );

  const install = (plan: FavPlan) => {
    setError(null);
    setStage({ step: 'installing', plan });
    // Only what the plan found can go in: the rest is said already.
    const going = new Set(plan.items.map((i) => i.projectId));
    ipc
      .modsFavInstall(
        instance.id,
        picks.filter((p) => going.has(p.projectId)),
      )
      .then((report) => {
        setStage({ step: 'done', report, undone: null });
        onDone();
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'plan', plan });
      });
  };

  useEffect(() => {
    start.current = install;
  });

  const undo = (report: FavReport) => {
    if (undoing) return;
    setUndoing(true);
    setError(null);
    withCopy(instance.id, (withoutCopy) => ipc.modsFavUndo(instance.id, report.paths, withoutCopy))
      .then((count) => {
        setStage({ step: 'done', report, undone: count });
        onDone();
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
      })
      .finally(() => {
        setUndoing(false);
      });
  };

  const close = () => {
    if (stage.step === 'installing' || undoing) return;
    onClose();
  };

  return (
    <Dialog title={title ?? t.installTitle({ name: instance.displayName })} onClose={close} wide>
      <div className={forms.form}>
        {stage.step === 'planning' && <p role="status">{t.planning}</p>}
        {(stage.step === 'plan' || stage.step === 'installing') && (
          <>
            <p className={styles.lead}>{t.installLead({ target: targetOf(instance) })}</p>
            {stage.plan.items.length > 0 && (
              <PlanList title={t.willInstall} items={stage.plan.items} />
            )}
            {stage.plan.needed.length > 0 && (
              <PlanList title={t.needed} items={stage.plan.needed} />
            )}
            {(stage.plan.refused.length > 0 || unfit.length > 0) && (
              <section className={styles.planPart}>
                <h4 className={styles.planTitle}>{t.notFitting}</h4>
                <ul className={styles.planRows}>
                  {stage.plan.refused.map((r) => (
                    <li key={`r-${r.title}`} className={styles.planRow}>
                      <bdi className={styles.planName}>{r.title}</bdi>
                      <span className={styles.muted}>{reasonText(r.reason)}</span>
                    </li>
                  ))}
                  {unfit.length > 0 && (
                    <li className={styles.planRow}>
                      <bdi className={styles.planName}>
                        {unfit.map((c) => c.title || c.slug).join(', ')}
                      </bdi>
                      <span className={styles.muted}>
                        {t.reasons.noVersion({ target: targetOf(instance) })}
                      </span>
                    </li>
                  )}
                </ul>
              </section>
            )}
            {stage.plan.items.length === 0 && error === null && (
              <Notice tone="info">{t.nothingToInstall({ name: instance.displayName })}</Notice>
            )}
            {stage.step === 'plan' &&
              stage.plan.approval !== null &&
              stage.plan.items.length > 0 && (
                <Notice tone="warning">
                  <p>
                    <strong>
                      {metered.approvalTitle({ size: formatBytes(stage.plan.approval.bytes) })}
                    </strong>
                  </p>
                  <p>
                    {stage.plan.approval.reason === 'over_limit'
                      ? metered.approvalOverLimit({
                          size: formatBytes(stage.plan.approval.bytes),
                          used: formatBytes(stage.plan.approval.monthBytes),
                          limit: formatBytes(stage.plan.approval.monthlyLimitMib * MIB),
                        })
                      : metered.approvalLarge({
                          files: stage.plan.approval.files,
                          size: formatBytes(stage.plan.approval.bytes),
                        })}
                  </p>
                </Notice>
              )}
            {stage.step === 'installing' && (
              <div role="status" className={styles.progress}>
                <p>
                  {t.installing({
                    done: done?.done ?? 0,
                    total: done?.total ?? stage.plan.items.length,
                  })}
                </p>
                <ProgressBar
                  value={done === null ? null : done.done}
                  max={done?.total ?? stage.plan.items.length}
                  label={t.installing({
                    done: done?.done ?? 0,
                    total: done?.total ?? stage.plan.items.length,
                  })}
                />
              </div>
            )}
            {error !== null && <Notice tone="danger">{error}</Notice>}
            <div className={forms.actions}>
              {stage.plan.items.length > 0 && (
                <Button
                  variant="primary"
                  aria-disabled={stage.step === 'installing'}
                  onClick={() => {
                    if (stage.step === 'plan') install(stage.plan);
                  }}
                >
                  {t.installButton({
                    count: stage.plan.items.length + stage.plan.needed.length,
                    size: formatBytes(stage.plan.totalBytes),
                  })}
                </Button>
              )}
              <Button
                aria-disabled={stage.step === 'installing'}
                onClick={() => {
                  if (stage.step === 'installing') {
                    void ipc.modsCancel(instance.id).catch(() => undefined);
                    return;
                  }
                  onClose();
                }}
              >
                {t.cancel}
              </Button>
            </div>
          </>
        )}
        {stage.step === 'done' && (
          <>
            <Notice tone="info">
              <p>
                {stage.undone === null
                  ? t.installedCount({ count: stage.report.added })
                  : t.undone({ count: stage.undone })}
              </p>
              {stage.report.skipped.length > 0 && stage.undone === null && (
                <p>{t.skipped({ names: stage.report.skipped.map((s) => s.title).join(', ') })}</p>
              )}
            </Notice>
            {error !== null && <Notice tone="danger">{error}</Notice>}
            <div className={forms.actions}>
              {after}
              <Button
                variant={after === undefined ? 'primary' : 'secondary'}
                aria-disabled={undoing}
                onClick={close}
              >
                {t.close}
              </Button>
              {stage.undone === null && stage.report.paths.length > 0 && (
                <Button
                  aria-disabled={undoing}
                  onClick={() => {
                    undo(stage.report);
                  }}
                >
                  {t.undo}
                </Button>
              )}
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}

/** A refused project's reason in words; one the launcher does not know reads as failed. */
function reasonText(reason: string): string {
  const found: unknown = (strings.mods.favs.reasons as Record<string, unknown>)[reason];
  return typeof found === 'string' ? found : strings.mods.favs.reasons.failed;
}

function PlanList({ title, items }: { title: string; items: FavPlanItem[] }) {
  const t = strings.mods.favs;
  return (
    <section className={styles.planPart}>
      <h4 className={styles.planTitle}>
        {title} <span className={styles.count}>{items.length}</span>
      </h4>
      <ul className={styles.planRows}>
        {items.map((item) => (
          <li key={item.projectId} className={styles.planRow}>
            <ProjectIcon
              hit={{ icon: item.icon, title: item.title, slug: item.title }}
              className={styles.planIcon}
            />
            <bdi className={styles.planName}>{item.title}</bdi>
            <span className={styles.muted}>
              <bdi dir="ltr">{item.number}</bdi>
              {item.neededBy !== null && ` · ${t.neededBy({ name: item.neededBy })}`}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
