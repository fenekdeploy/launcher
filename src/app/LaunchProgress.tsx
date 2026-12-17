import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../components/Button';
import { Icon } from '../components/Icon';
import { InstanceTile } from '../components/InstanceTile';
import { LoadingGrid } from '../components/Loading';
import { Notice } from '../components/Notice';
import { ProgressBar } from '../components/ProgressBar';
import type { InstanceSummary, RunSummary } from '../lib/contracts';
import { ipc } from '../lib/ipc';
import { strings } from '../lib/strings';
import { useCommand } from '../lib/useCommand';
import { onPhone } from '../features/instances/onPhone';
import { BarSnow } from '../features/themes/Snow';
import { clock, startView, type Step, type StepId } from './startView';
import bar from './LaunchBar.module.css';
import styles from './LaunchProgress.module.css';

const phone = onPhone();

/**
 * The launch bar while the game starts, in place of a still "Starting…": the
 * step going on, the time against the installation's last start, a bar of blocks and
 * the game's last line in grey. A press opens the steps with their times (a sheet on a
 * phone); Stop ends the start.
 */
export function LaunchProgress({
  run,
  instance,
  onOpenConsole,
}: {
  run: RunSummary;
  instance: InstanceSummary;
  /** App's own way to the console: on a phone a screen, never a second window. */
  onOpenConsole?: (() => void) | undefined;
}) {
  const t = strings.startup;
  const [now, setNow] = useState(() => Date.now());
  const [open, setOpen] = useState(false);
  const own = useRef<HTMLElement>(null);
  const cardId = useId();
  const stop = useCommand((requestId: string, id: string) => ipc.stopGame(id, 'now', requestId));
  useEffect(() => {
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, []);
  useEffect(() => {
    if (!open) return;
    const close = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    // A press anywhere else closes it too; the strip's own press toggles it.
    const away = (e: PointerEvent) => {
      if (!(e.target instanceof Node) || !own.current?.contains(e.target)) setOpen(false);
    };
    window.addEventListener('keydown', close);
    window.addEventListener('pointerdown', away);
    return () => {
      window.removeEventListener('keydown', close);
      window.removeEventListener('pointerdown', away);
    };
  }, [open]);

  const loader = instance.loader === null ? null : strings.loaders.names[instance.loader.kind];
  const view = startView(run, loader !== null, now);
  const s = view.startup;
  const name = (id: StepId, done: boolean): string => {
    switch (id) {
      case 'check':
        return done ? t.checkDone : t.check;
      case 'java':
        return done ? t.javaDone : t.java;
      case 'loader':
        return done ? t.loaderDone({ loader: loader ?? '' }) : t.loader({ loader: loader ?? '' });
      case 'mods':
        return t.mods;
      case 'game':
        return t.game;
      case 'window':
        return t.window;
    }
  };
  const phase = view.quiet ? t.thinking : name(view.current, false);
  const count =
    view.current === 'mods' && s?.mods !== undefined ? t.modsCount({ count: s.mods }) : null;
  const time = clock(view.elapsedMs);
  const before = s?.before;
  // The last start is read when the game starts: until then, the time alone.
  const compare =
    s === null ? null : before !== undefined ? t.usually({ time: clock(before.ms) }) : t.first;
  const stopping = stop.pending;

  return (
    <section
      ref={own}
      className={[bar.bar, styles.bar, phone && styles.phone].filter(Boolean).join(' ')}
      aria-label={strings.nav.launchBar}
    >
      <BarSnow />
      {open && (
        <div className={styles.card} id={cardId} role="region" aria-label={t.steps}>
          <div className={styles.head}>
            <h3>{t.title}</h3>
            <span className={styles.muted}>{time}</span>
          </div>
          {view.quiet && <Notice tone="warning">{t.quiet}</Notice>}
          <ol className={styles.steps}>
            {view.steps.map((step) => (
              <StepRow
                key={step.id}
                step={step}
                name={
                  view.quiet && step.state === 'now'
                    ? t.thinking
                    : name(step.id, step.state === 'done')
                }
                count={
                  step.id === 'mods' && s?.mods !== undefined
                    ? t.modsCount({ count: s.mods })
                    : null
                }
              />
            ))}
          </ol>
          {s?.firstStart === true && loader !== null && (
            <p className={styles.muted}>{t.firstFiles({ loader })}</p>
          )}
          <div className={styles.foot}>
            <span>
              {before !== undefined
                ? t.lastTime({ time: clock(before.ms) })
                : s !== null && t.first}
            </span>
            <Button
              size="small"
              variant="ghost"
              onClick={() => {
                if (onOpenConsole !== undefined) onOpenConsole();
                else if (!phone) void ipc.openConsole();
              }}
            >
              <Icon name="console" size={16} />
              {strings.nav.console}
            </Button>
          </div>
        </div>
      )}
      <InstanceTile id={instance.id} size={40} />
      <button
        type="button"
        className={styles.strip}
        aria-expanded={open}
        aria-controls={open ? cardId : undefined}
        onClick={() => {
          setOpen((o) => !o);
        }}
      >
        <span className={styles.line}>
          {!phone && (
            <span className={styles.name} dir="auto">
              {instance.displayName}
            </span>
          )}
          <span className={styles.phase} role="status">
            {phase}
            {count !== null && !view.quiet && !phone && <> · {count}</>}
          </span>
          <span className={styles.details}>
            {phone || compare === null ? time : `${time} · ${compare}`}
          </span>
        </span>
        <ProgressBar value={view.percent} label={t.steps} className={styles.progress} />
      </button>
      <div className={styles.end}>
        <Button
          variant="secondary"
          className={phone ? styles.square : undefined}
          aria-label={phone ? t.stop : undefined}
          title={phone ? t.stop : undefined}
          aria-disabled={stopping || undefined}
          onClick={() => {
            if (!stopping) void stop.run(run.runId);
          }}
        >
          {phone ? <Icon name="stop" size={18} /> : stopping ? t.stopping : t.stop}
        </Button>
      </div>
    </section>
  );
}

function StepRow({ step, name, count }: { step: Step; name: string; count: string | null }) {
  const t = strings.startup;
  return (
    <li className={[styles.step, styles[step.state]].join(' ')}>
      {step.state === 'done' ? (
        <Icon name="check" size={16} className={styles.done} />
      ) : step.state === 'now' ? (
        <LoadingGrid />
      ) : (
        <span aria-hidden="true" />
      )}
      <span>
        {name}
        {count !== null && <span className={styles.count}> · {count}</span>}
      </span>
      <span className={styles.time}>
        {step.ms === null
          ? null
          : step.state === 'done' && step.ms < 60_000
            ? t.seconds({ seconds: step.ms / 1000 })
            : clock(step.ms)}
      </span>
    </li>
  );
}
