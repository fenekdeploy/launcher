import { useEffect, useState, type ReactNode } from 'react';
import { clock, startView } from '../../app/startView';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import { LoadingGrid } from '../../components/Loading';
import { LogLines } from '../../components/LogLines';
import { ProgressBar } from '../../components/ProgressBar';
import type {
  ConsoleFile,
  ConsoleStep,
  ConsoleStepId,
  ConsoleTask,
  CrashKind,
} from '../../lib/contracts';
import { formatBytes } from '../../lib/format';
import { isolate, localizeError, numberLocale, strings } from '../../lib/strings';
import { crashText } from '../diagnostics/crashText';
import { formatDuration } from '../instances/lastRunLine';
import { allLines } from './allLines';
import styles from './StepsView.module.css';

const t = strings.console.task;
const start = strings.startup;
/** The lines of a step shown at once; the rest are in "All lines". */
const STEP_LINES = 200;

/** The step whose files are all asked for. */
export interface Whole {
  task: number;
  step: ConsoleStepId;
}

interface StepsViewProps {
  tasks: readonly ConsoleTask[];
  now: number;
  /** A phone's screen: the counts under the bar, no Cancel (it is in "Downloads"). */
  phone: boolean;
  whole: Whole | null;
  onWhole: (whole: Whole | null) => void;
  onCancel: (task: number) => void;
  /** The fix of the last crash, in the main window. */
  onFix: (install: boolean) => void;
}

/** "42 s", "8 min", "1 h 5 min". */
function short(ms: number): string {
  const seconds = Math.max(1, Math.round(ms / 1000));
  if (seconds < 60) return t.seconds({ count: seconds });
  const minutes = Math.round(ms / 60_000);
  return minutes < 60
    ? t.minutes({ count: minutes })
    : t.hours({ hours: Math.floor(minutes / 60), minutes: minutes % 60 });
}

/** A size, which keeps its own order in a line that reads from the right. */
function bytesOf(bytes: number): string {
  return isolate(formatBytes(bytes));
}

/** How long a step took or has gone on. */
function stepTime(ms: number, over: boolean): string {
  return over && ms < 60_000 ? start.seconds({ seconds: ms / 1000 }) : clock(ms);
}

function timeOfDay(at: string): string {
  const date = new Date(at);
  return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`;
}

function between(from: string | null, to: string | null, now: number): number {
  if (from === null) return 0;
  return Math.max(0, (to === null ? now : Date.parse(to)) - Date.parse(from));
}

/**
 * The console's "Steps": a card for each installation, repair and start of the
 * game, newest first, with its steps. What failed opens with its cause and the way to
 * fix it; what is over is one line until it is opened.
 */
export function StepsView(props: StepsViewProps) {
  const { tasks } = props;
  const lastStart = tasks.find((task) => task.kind === 'start')?.id;
  if (tasks.length === 0) return <p className={styles.empty}>{strings.console.stepsEmpty}</p>;
  return (
    <div className={styles.tasks}>
      {tasks.map((task, index) => (
        <TaskCard
          key={task.id}
          {...props}
          task={task}
          newest={index === 0}
          lastStart={task.id === lastStart}
        />
      ))}
    </div>
  );
}

/**
 * Causes that stop a start. The loader or the game may still show a window about them, so
 * a window alone does not say that the game was there.
 */
const STOPS_START: ReadonlySet<CrashKind> = new Set([
  'jvm_option',
  'heap_unavailable',
  'java_too_old',
  'java_too_new',
  'missing_dependency',
  'wrong_dependency_version',
  'wrong_minecraft_version',
  'loader_too_old',
  'incompatible_mods',
  'duplicate_mods',
  'mod_for_other_loader',
  'corrupt_mod_file',
  'mod_failed_to_load',
  'optifine_conflict',
  'pack_needs_memory',
  'opengl_unsupported',
  'missing_native_library',
  'broken_installation',
]);

/** The start broke off before the game was there. */
function notStarted(task: ConsoleTask): boolean {
  const kind = task.run?.diagnosis?.kind;
  return (
    task.state === 'failed' &&
    (task.openedAt === null || (kind !== undefined && STOPS_START.has(kind)))
  );
}

type Tone = 'good' | 'bad' | 'plain';

/** The line under a task's name. */
function status(task: ConsoleTask, now: number): { tone: Tone; text: string; rest: string | null } {
  const where = [
    task.versionId === null ? null : `Minecraft\u00a0${task.versionId}`,
    task.loader === null ? null : strings.loaders.names[task.loader.kind],
  ]
    .filter((part) => part !== null)
    .join(', ');
  const at = where === '' ? null : where;
  const took = between(task.startedAt, task.endedAt, now);
  if (task.kind === 'start') {
    const { run, openedAt } = task;
    if (task.state === 'running')
      return {
        tone: 'plain',
        text: openedAt === null ? t.starting : strings.console.gameRunning,
        rest: at,
      };
    if (task.state === 'failed')
      return { tone: 'bad', text: notStarted(task) ? t.startFailed : t.crashed, rest: null };
    if (openedAt === null && (run?.state === 'stopped' || run?.state === 'cancelled'))
      return { tone: 'plain', text: t.startStopped, rest: at };
    const played = between(openedAt ?? task.startedAt, task.endedAt, now);
    return { tone: 'plain', text: t.played({ duration: formatDuration(played) }), rest: at };
  }
  const repair = task.kind === 'repair';
  switch (task.state) {
    case 'running':
      return { tone: 'plain', text: repair ? t.repairing : t.installing, rest: at };
    case 'failed':
      return { tone: 'bad', text: repair ? t.repairFailed : t.installFailed, rest: at };
    case 'cancelled':
      return { tone: 'plain', text: repair ? t.repairCancelled : t.installCancelled, rest: at };
    case 'done':
      return {
        tone: 'good',
        text: (repair ? t.repaired : t.installed)({ duration: short(took) }),
        rest: t.brought({ files: task.files, bytes: bytesOf(task.bytes) }),
      };
  }
}

function TaskCard({
  task,
  newest,
  lastStart,
  now,
  phone,
  whole,
  onWhole,
  onCancel,
  onFix,
}: Omit<StepsViewProps, 'tasks'> & { task: ConsoleTask; newest: boolean; lastStart: boolean }) {
  const running = task.state === 'running';
  // What goes on, and what has just failed, is always open.
  const fixed = running || (task.state === 'failed' && newest);
  const [opened, setOpened] = useState(false);
  const open = fixed || opened;
  const line = status(task, now);
  const [cancelled, setCancelled] = useState(false);
  const head = (
    <>
      <h2>
        <bdi>{task.name}</bdi>
      </h2>
      <span className={styles.when}>
        {task.endedAt === null
          ? clock(between(task.openedAt ?? task.startedAt, null, now))
          : timeOfDay(task.endedAt)}
      </span>
    </>
  );
  const below = (
    <span className={styles.sub}>
      <span className={line.tone === 'plain' ? undefined : styles[line.tone]}>{line.text}</span>
      {line.rest !== null && ` · ${line.rest}`}
    </span>
  );
  return (
    <section className={styles.task} aria-label={task.name}>
      {fixed ? (
        <div className={styles.head}>
          {head}
          {running && task.kind !== 'start' && !phone && (
            <Button
              size="small"
              aria-disabled={cancelled || undefined}
              onClick={() => {
                if (cancelled) return;
                setCancelled(true);
                onCancel(task.id);
              }}
            >
              {cancelled ? strings.install.cancelling : strings.install.cancel}
            </Button>
          )}
          {below}
        </div>
      ) : (
        <button
          type="button"
          className={[styles.head, styles.opens].join(' ')}
          aria-expanded={open}
          onClick={() => {
            setOpened(!opened);
          }}
        >
          {head}
          <Icon name={open ? 'up' : 'chevr'} size={16} mirror={!open} />
          {below}
        </button>
      )}
      {open && (
        <>
          <Why task={task} lastStart={lastStart} onFix={onFix} />
          <ol className={styles.steps}>
            {task.kind === 'start' ? (
              <StartRows task={task} now={now} phone={phone} />
            ) : (
              task.steps.map((step) => (
                <InstallRow
                  key={step.id}
                  task={task}
                  step={step}
                  now={now}
                  phone={phone}
                  whole={whole?.task === task.id && whole.step === step.id}
                  onWhole={onWhole}
                />
              ))
            )}
          </ol>
        </>
      )}
    </section>
  );
}

/** Why a task failed, in plain words, with the way to fix a crash. */
function Why({
  task,
  lastStart,
  onFix,
}: {
  task: ConsoleTask;
  lastStart: boolean;
  onFix: (install: boolean) => void;
}) {
  if (task.state !== 'failed') return null;
  const diagnosis = task.run?.diagnosis ?? null;
  if (diagnosis !== null) {
    const text = crashText(diagnosis);
    const needed =
      diagnosis.kind === 'missing_dependency' && diagnosis.actions.includes('update_mod')
        ? diagnosis.details.dependency
        : undefined;
    return (
      <div className={styles.why}>
        <strong>{text.title}</strong>
        <p dir="auto">
          {text.cause} {text.fix}
        </p>
        {/* The main window keeps the last crash only. */}
        {lastStart && (
          <div>
            <Button
              size="small"
              variant="primary"
              onClick={() => {
                onFix(needed !== undefined);
              }}
            >
              {needed === undefined ? t.howToFix : strings.crash.installMod({ title: needed })}
            </Button>
          </div>
        )}
      </div>
    );
  }
  const error = task.error ?? task.run?.error ?? null;
  const failures: Record<string, string | undefined> = strings.mods.pack.failures;
  const text =
    error !== null
      ? localizeError(error)
      : task.reason === null
        ? null
        : ((Object.hasOwn(failures, task.reason) ? failures[task.reason] : undefined) ??
          task.reason);
  return (
    text !== null && (
      <div className={styles.why}>
        <p dir="auto">{text}</p>
      </div>
    )
  );
}

/** The loading grids beside the files, and on a phone the step's too, move their light with
 * each reading: animated, they kept a phone drawing 60 frames a second. */
const turnOf = (now: number) => Math.floor(now / 1000);

interface RowProps {
  state: 'done' | 'now' | 'later' | 'failed';
  name: string;
  more?: string | null;
  warn?: string | null;
  time?: string | null;
  /** Open before it is pressed. */
  openFirst?: boolean;
  /** The grid's light, moved by each reading (a phone). */
  turn?: number | undefined;
  children?: ReactNode;
}

/** One step; with something inside, a press opens it. */
function Row({ state, name, more, warn, time, openFirst = false, turn, children }: RowProps) {
  const [chosen, setChosen] = useState<boolean | null>(null);
  const inside = children !== undefined && children !== null && children !== false;
  const open = inside && (chosen ?? openFirst);
  const line = (
    <>
      {state === 'done' ? (
        <Icon name="check" size={16} className={styles.check} />
      ) : state === 'now' ? (
        <LoadingGrid turn={turn} />
      ) : state === 'failed' ? (
        <Icon name="x" size={16} className={styles.cross} />
      ) : (
        <span aria-hidden="true" />
      )}
      <span>
        <span className={styles.name}>{name}</span>
        {more != null && <span className={styles.more}> · {more}</span>}
        {warn != null && <span className={styles.warned}> · {warn}</span>}
      </span>
      <span className={styles.more}>{time}</span>
      {inside ? <Icon name={open ? 'up' : 'chevr'} size={16} mirror={!open} /> : <span />}
    </>
  );
  return (
    <li>
      {inside ? (
        <button
          type="button"
          className={styles.row}
          data-state={state}
          aria-expanded={open}
          onClick={() => {
            setChosen(!open);
          }}
        >
          {line}
        </button>
      ) : (
        <div className={styles.row} data-state={state}>
          {line}
        </div>
      )}
      {open && <div className={styles.inside}>{children}</div>}
    </li>
  );
}

/** A step's name as it stands: to do, going on (or broken off) or done. */
function installName(task: ConsoleTask, step: ConsoleStep): string {
  const at = step.state === 'done' ? 'done' : step.state === 'later' ? 'later' : 'now';
  const java = { java: task.java === null ? 'none' : String(task.java) };
  switch (step.id) {
    case 'catalog':
    case 'backup':
      return t.steps[step.id][at === 'later' ? 'now' : at];
    case 'mods':
      return t.steps.mods[at];
    case 'game':
      return t.steps[task.kind === 'repair' ? 'repair' : 'game'][at](java);
    case 'loader':
      return t.steps.loader[at]({
        loader: task.loader === null ? '' : strings.loaders.names[task.loader.kind],
      });
  }
}

function InstallRow({
  task,
  step,
  now,
  phone,
  whole,
  onWhole,
}: {
  task: ConsoleTask;
  step: ConsoleStep;
  now: number;
  phone: boolean;
  whole: boolean;
  onWhole: (whole: Whole | null) => void;
}) {
  const { counts } = step;
  const going = step.state === 'now';
  const counted =
    counts.totalFiles === 0
      ? null
      : going || step.state === 'failed'
        ? t.count({ done: counts.files, total: counts.totalFiles })
        : new Intl.NumberFormat(numberLocale()).format(counts.totalFiles);
  const bytes =
    counts.totalBytes === 0
      ? null
      : strings.install.bytes({
          done: bytesOf(counts.bytes),
          total: bytesOf(counts.totalBytes),
        });
  const speed =
    counts.bytesPerSecond === undefined
      ? null
      : strings.install.speed({ rate: bytesOf(counts.bytesPerSecond) });
  const [done, total] =
    counts.totalBytes > 0 ? [counts.bytes, counts.totalBytes] : [counts.files, counts.totalFiles];
  const under = (phone ? [counted, bytes] : [bytes, speed]).filter((part) => part !== null);
  const files = step.files ?? [];
  const name = installName(task, step);
  return (
    <Row
      state={step.state}
      turn={phone ? turnOf(now) : undefined}
      name={name}
      more={phone ? null : counted}
      time={
        step.startedAt === null
          ? null
          : stepTime(between(step.startedAt, step.endedAt, now), step.endedAt !== null)
      }
      openFirst={going || step.state === 'failed'}
    >
      {(going || files.length > 0) && (
        <>
          {going && (
            <ProgressBar
              value={total > 0 ? Math.min(100, Math.floor((done / total) * 100)) : null}
              label={name}
              className={styles.bar}
            />
          )}
          {going && under.length > 0 && <span className={styles.under}>{under.join(' · ')}</span>}
          {files.length > 0 && (
            <ul className={styles.files} data-whole={whole || undefined}>
              {files.map((file) => (
                <FileRow key={file.id} file={file} turn={turnOf(now)} />
              ))}
            </ul>
          )}
          {(whole || step.listed > files.length) && (
            <button
              type="button"
              className={styles.all}
              onClick={() => {
                onWhole(whole ? null : { task: task.id, step: step.id });
              }}
            >
              {whole ? t.fewerFiles : t.allFiles}
            </button>
          )}
        </>
      )}
    </Row>
  );
}

function FileRow({ file, turn }: { file: ConsoleFile; turn: number }) {
  return (
    <li className={styles.file} data-state={file.state}>
      {file.state === 'now' ? (
        <LoadingGrid turn={turn} />
      ) : file.state === 'again' ? (
        <Icon name="refresh" size={14} />
      ) : file.state === 'failed' ? (
        <Icon name="x" size={14} />
      ) : (
        <Icon name="check" size={14} className={styles.check} />
      )}
      <span dir="ltr">{file.name}</span>
      <span>
        {file.state === 'again'
          ? t.again
          : file.state === 'failed'
            ? t.notCame
            : bytesOf(file.size)}
      </span>
    </li>
  );
}

/** The steps of a start, those of the launch bar, each with its own lines. */
function StartRows({ task, now, phone }: { task: ConsoleTask; now: number; phone: boolean }) {
  const { run } = task;
  if (run === null) return null;
  const loader = task.loader === null ? null : strings.loaders.names[task.loader.kind];
  const until = task.openedAt ?? task.endedAt;
  const view = startView(run, loader !== null, until === null ? now : Date.parse(until));
  const broken = notStarted(task);
  const begun = Date.parse(run.startedAt);
  // Once the window opened, or the start is over, the steps left are not to come.
  const steps = view.steps.filter((step) => until === null || step.state !== 'later');
  return steps.map((step, index) => {
    const over = until !== null || step.state === 'done';
    const state =
      step.state !== 'now' || until === null
        ? step.state
        : broken
          ? 'failed'
          : task.openedAt === null
            ? 'later'
            : 'done';
    const from = begun + steps.slice(0, index).reduce((sum, s) => sum + (s.ms ?? 0), 0);
    const done = state === 'done';
    const name = {
      check: done ? start.checkDone : start.check,
      java: done ? start.javaDone : start.java,
      loader: (done ? start.loaderDone : start.loader)({ loader: loader ?? '' }),
      mods: done ? t.modsLoaded : start.mods,
      game: done ? t.gameLoaded : start.game,
      window: start.window,
    }[step.id];
    const mods = step.id === 'mods' ? view.startup?.mods : undefined;
    return (
      <Row
        key={step.id}
        state={state}
        turn={phone ? turnOf(now) : undefined}
        name={view.quiet && state === 'now' ? start.thinking : name}
        more={mods === undefined || phone ? null : start.modsCount({ count: mods })}
        warn={state === 'failed' && task.errors > 0 ? t.errors({ count: task.errors }) : null}
        time={step.ms === null ? null : stepTime(step.ms, over)}
      >
        {over && step.ms !== null && state !== 'later' && (
          <StepLines from={from} to={from + step.ms} />
        )}
      </Row>
    );
  });
}

/** What was printed during a step that is over, read when it is opened. */
function StepLines({ from, to }: { from: number; to: number }) {
  const [lines, setLines] = useState<string[] | null>(null);
  useEffect(() => {
    let gone = false;
    const show = (kept: string[]) => {
      if (!gone) setLines(kept);
    };
    allLines().then(
      (entries) => {
        show(
          entries
            .filter((entry) => {
              const at = Date.parse(entry.at);
              return at >= from && at <= to;
            })
            .slice(-STEP_LINES)
            .map((entry) => entry.text),
        );
      },
      () => {
        show([]);
      },
    );
    return () => {
      gone = true;
    };
  }, [from, to]);
  if (lines === null) return null;
  if (lines.length === 0) return <span className={styles.under}>{t.noLines}</span>;
  return (
    <LogLines lines={lines} className={styles.lines} focusable label={strings.console.logLabel} />
  );
}
