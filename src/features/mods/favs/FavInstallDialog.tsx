import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '../../../components/Button';
import { Dialog } from '../../../components/Dialog';
import { Notice } from '../../../components/Notice';
import { ProgressBar } from '../../../components/ProgressBar';
import forms from '../../../components/forms.module.css';
import type {
  ContentJobView,
  FavCard,
  FavPick,
  FavPlan,
  FavPlanItem,
  InstanceSummary,
} from '../../../lib/contracts';
import { formatBytes } from '../../../lib/format';
import { describeIpcError, ipc } from '../../../lib/ipc';
import { strings } from '../../../lib/strings';
import { enqueueContent, whenContentOver } from '../../downloads/contentJobs';
import { ProjectIcon } from '../CatalogTile';
import { targetOf } from './target';
import styles from './Favs.module.css';

const MIB = 1024 * 1024;

type Stage =
  | { step: 'planning' }
  | { step: 'plan'; plan: FavPlan }
  | { step: 'installing'; plan: FavPlan; job: string | null }
  | { step: 'done'; job: ContentJobView };

/**
 * "Install the fitting ones": what each fitting project of the folder brings, what
 * it needs and what will not go in, then one job of the content queue for all of
 * it through the usual checks. The dialog closes at once and "Downloads" shows the job,
 * where what went in can be taken out again; with more actions (`after`) it stays to
 * offer them once the job is over.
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
  /** More actions once it went in: the dialog waits for the job to offer them. */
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

  const install = (plan: FavPlan) => {
    setError(null);
    setStage({ step: 'installing', plan, job: null });
    // Only what the plan found can go in: the rest is said already.
    const going = new Set(plan.items.map((i) => i.projectId));
    const chosen = picks.filter((p) => going.has(p.projectId));
    enqueueContent(instance.id, title ?? instance.displayName, {
      kind: 'fav_install',
      picks: chosen,
    })
      .then((job) => {
        const over = whenContentOver(job, (view) => {
          setDone(view.total > 0 ? { done: view.done, total: view.total } : null);
        });
        void over.then(() => {
          onDone();
        });
        // "Downloads" shows the job from here on.
        if (after === undefined) {
          onClose();
          return;
        }
        setStage({ step: 'installing', plan, job });
        void over.then((view) => {
          if (view === null) {
            onClose();
          } else if (view.state === 'failed') {
            setError(view.error === null ? null : describeIpcError(view.error));
            setStage({ step: 'plan', plan });
          } else {
            setStage({ step: 'done', job: view });
          }
        });
      })
      .catch((e: unknown) => {
        setError(describeIpcError(e));
        setStage({ step: 'plan', plan });
      });
  };

  useEffect(() => {
    start.current = install;
  });

  const close = () => {
    if (stage.step === 'installing') return;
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
                aria-disabled={stage.step === 'installing' && stage.job === null}
                onClick={() => {
                  if (stage.step === 'installing') {
                    if (stage.job !== null)
                      void ipc.modsCancelContent(stage.job).catch(() => undefined);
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
              <p>{t.installedCount({ count: stage.job.done })}</p>
              {stage.job.failed > 0 && (
                <p>{strings.downloads.content.favSkipped({ count: stage.job.failed })}</p>
              )}
            </Notice>
            <div className={forms.actions}>
              {after}
              <Button variant="secondary" onClick={close}>
                {t.close}
              </Button>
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
