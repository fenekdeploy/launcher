import { useEffect, useMemo, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Segmented } from '../../components/Segmented';
import type { ConsoleEntry, ConsoleRun, ConsoleTask, StopHow } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { LANGUAGE_STORAGE_KEY, storedLanguage, strings } from '../../lib/strings';
import { applyTheme, storedTheme, THEME_STORAGE_KEY } from '../../lib/theme';
import { APPEARANCE_STORAGE_KEY, showAppearance, storedAppearance } from '../themes/apply';
import { useLanguage } from '../../lib/useLanguage';
import { openCrashSheet } from '../instances/crashSheetOpen';
import { LogShareDialog } from '../logShare/LogShareDialog';
import { MoreMenu } from '../../app/MoreMenu';
import { allLines, CORE_PAGE, KEEP } from './allLines';
import { clock, EVERYTHING, type Filter, filtered } from './filter';
import { LinesView } from './LinesView';
import { grown, NO_LINES } from './rows';
import { StepsView, type Whole } from './StepsView';
import { usePoll } from './usePoll';
import buttons from '../../components/Button.module.css';
import styles from './ConsoleApp.module.css';

const t = strings.console;
const runs = strings.runs;
/** The window's own choices, kept in this computer's local storage. */
export const WRAP_STORAGE_KEY = 'console.wrap';
export const ON_TOP_STORAGE_KEY = 'console.onTop';
export const VIEW_STORAGE_KEY = 'console.view';

function storedFlag(key: string, fallback: boolean): boolean {
  try {
    const value = window.localStorage.getItem(key);
    return value === null ? fallback : value === 'true';
  } catch {
    return fallback;
  }
}

function storedView(): ConsoleView {
  try {
    return window.localStorage.getItem(VIEW_STORAGE_KEY) === 'lines' ? 'lines' : 'steps';
  } catch {
    return 'steps';
  }
}

function storeView(view: ConsoleView) {
  try {
    window.localStorage.setItem(VIEW_STORAGE_KEY, view);
  } catch {
    // Not kept: the next window opens on the steps.
  }
}

function storeFlag(key: string, value: boolean) {
  try {
    window.localStorage.setItem(key, String(value));
  } catch {
    // Not kept: the window still does what was chosen.
  }
}

/**
 * What "Stop game" shows: nothing, the button, the game closing with a
 * save, or the question about a game that has been quiet too long. Kept as a word, so a
 * read that changes nothing renders nothing.
 */
type StopView = 'none' | 'running' | 'closing' | 'overdue';

function stopView(run: ConsoleRun | undefined): StopView {
  // A crash search's run is no game of the player's.
  if (run === undefined || run.probe === true) return 'none';
  if (run.state === 'running') return 'running';
  if (run.state === 'stopping') return run.stopOverdue === true ? 'overdue' : 'closing';
  return 'none';
}

/** How often the window asks the core for new lines. */
export const POLL_MS = 300;
/** The steps are read less often: their times go by the second. */
export const STEPS_POLL_MS = 1000;
type ConsoleView = 'steps' | 'lines';
/** A line as copied: the tag in capitals marks the source in plain text. */
function line(entry: ConsoleEntry): string {
  const ms = String(new Date(entry.at).getMilliseconds()).padStart(3, '0');
  return `${clock(entry.at)}.${ms} ${t.sourceTag[entry.source]} ${entry.text}`;
}

/** The game that runs now, as the steps know it. */
function runningGame(tasks: readonly ConsoleTask[]): ConsoleRun | undefined {
  const run = tasks.find((task) => task.kind === 'start' && task.state === 'running')?.run;
  return run == null ? undefined : { state: run.state, stopOverdue: run.stopOverdue === true };
}

/**
 * The console: what the launcher did, step by step, and every line of the
 * launcher's journal and the game's output, live. It opens on the steps; the lines are
 * read only while they are on show. A window of its own on a
 * computer; on a phone a screen of the main window, with `onBack`.
 */
export function ConsoleApp({ onBack }: { onBack?: () => void } = {}) {
  const inWindow = onBack === undefined;
  const [shows, setShows] = useState(storedView);
  const inSteps = shows === 'steps';
  const [tasks, setTasks] = useState<readonly ConsoleTask[]>([]);
  const [now, setNow] = useState(() => Date.now());
  const [whole, setWhole] = useState<Whole | null>(null);
  const [log, setLog] = useState(NO_LINES);
  const [missed, setMissed] = useState(0);
  const [offline, setOffline] = useState(false);
  const [filter, setFilter] = useState(EVERYTHING);
  const [follow, setFollow] = useState(true);
  const [wrap, setWrap] = useState(() => storedFlag(WRAP_STORAGE_KEY, true));
  const [onTop, setOnTop] = useState(() => storedFlag(ON_TOP_STORAGE_KEY, false));
  const [stop, setStop] = useState<StopView>('none');
  // What Stop was pressed on; the next change shows what the game does.
  const [sentOn, setSentOn] = useState<StopView | null>(null);
  const stopSent = sentOn !== null && sentOn === stop;
  // The game cannot close with a save here: the question before a stop at once.
  const [asking, setAsking] = useState(false);
  const [copied, setCopied] = useState<'no' | 'yes' | 'failed'>('no');
  const [sharing, setSharing] = useState(false);
  const copyTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  // The console has no access to settings; it follows the language and the theme the
  // main window mirrors into local storage.
  const [wanted, setWanted] = useState(storedLanguage);
  const lang = useLanguage(wanted);
  useEffect(() => {
    if (!inWindow) {
      return () => {
        clearTimeout(copyTimer.current);
      };
    }
    const onStorage = (event: StorageEvent) => {
      if (event.key === LANGUAGE_STORAGE_KEY) setWanted(storedLanguage());
      if (event.key === THEME_STORAGE_KEY || event.key === APPEARANCE_STORAGE_KEY) {
        applyTheme(storedTheme());
        showAppearance(storedAppearance());
      }
    };
    window.addEventListener('storage', onStorage);
    // A theme kept after this window's first paint, before it listened.
    applyTheme(storedTheme());
    showAppearance(storedAppearance());
    return () => {
      window.removeEventListener('storage', onStorage);
      clearTimeout(copyTimer.current);
    };
  }, [inWindow]);
  useEffect(() => {
    if (!inWindow) return;
    try {
      void getCurrentWebviewWindow()
        .setAlwaysOnTop(onTop)
        .catch(() => undefined);
    } catch {
      // Outside the app (tests) there is no window to keep on top.
    }
  }, [inWindow, onTop]);
  useEffect(() => {
    if (!inWindow) return;
    try {
      void getCurrentWebviewWindow()
        .setTitle(t.windowTitle)
        .catch(() => undefined);
    } catch {
      // Outside the app (tests) there is no window to retitle.
    }
  }, [inWindow, lang]);

  /** What the game does now, from either reading. */
  const settle = (run: ConsoleRun | undefined) => {
    setOffline(false);
    const next = stopView(run);
    setStop(next);
    // A new state of the game answers the last press.
    setSentOn((sent) => (sent === next ? sent : null));
    if (next === 'none') setAsking(false);
  };
  const unreachable = () => {
    setOffline(true);
    // Without an answer the window cannot know that the game still runs.
    setStop('none');
  };
  const after = useRef(0);
  usePoll(!inSteps, POLL_MS, async () => {
    try {
      const from = after.current;
      const page = await ipc.readConsole(from);
      // The view was left and opened again meanwhile: the other read brought these lines.
      if (after.current !== from) return false;
      after.current = page.lastSeq;
      settle(page.run);
      if (page.missed > 0) setMissed((m) => m + page.missed);
      if (page.entries.length > 0) setLog((was) => grown(was, page.entries, KEEP));
      return page.entries.length >= CORE_PAGE;
    } catch {
      unreachable();
      return false;
    }
  });
  // The last reading of the steps, and which files were asked for with it.
  const seen = useRef<{ revision: number; tasks: readonly ConsoleTask[]; whole: Whole | null }>(
    null,
  );
  const readSteps = async () => {
    try {
      const last = seen.current?.whole === whole ? seen.current : null;
      const page = await ipc.readConsoleSteps(last?.revision ?? null, whole);
      if (page !== null) {
        seen.current = { revision: page.revision, tasks: page.tasks, whole };
        setTasks(page.tasks);
      }
      const known = seen.current?.tasks ?? [];
      // Times go on only while something does.
      if (known.some((task) => task.state === 'running')) setNow(Date.now());
      settle(runningGame(known));
    } catch {
      unreachable();
    }
    return false;
  };
  usePoll(inSteps, STEPS_POLL_MS, readSteps);

  const shown = useMemo(() => filtered(log.rows, filter), [log, filter]);

  const stopGame = (how: StopHow) => {
    setSentOn(stop);
    setAsking(false);
    ipc.consoleStopGame(how).then(
      (answer) => {
        if (answer === 'ask') {
          setSentOn(null);
          setAsking(true);
        }
      },
      () => {
        setSentOn(null);
      },
    );
  };

  // The lines on show, or all of them from the steps, which show none.
  const copy = () => {
    void (inSteps ? allLines() : Promise.resolve(shown.flatMap((row) => row.entries)))
      .then((lines) => navigator.clipboard.writeText(lines.map(line).join('\n')))
      .then(
        () => {
          setCopied('yes');
        },
        () => {
          setCopied('failed');
        },
      )
      .finally(() => {
        // A second press shows its own answer for the whole time.
        clearTimeout(copyTimer.current);
        copyTimer.current = setTimeout(() => {
          setCopied('no');
        }, 1500);
      });
  };

  // The pieces both toolbars share: a computer's one row, a phone's rows.
  const copyText = copied === 'yes' ? t.copied : copied === 'failed' ? t.copyFailed : t.copy;
  const share = () => {
    setSharing(true);
  };
  const clear = () => {
    setLog(NO_LINES);
    setMissed(0);
  };
  const views = (
    <Segmented
      label={t.viewLabel}
      options={(['steps', 'lines'] as const).map((item) => ({ value: item, label: t.views[item] }))}
      value={shows}
      compact={inWindow}
      onChange={(next) => {
        setShows(next);
        storeView(next);
      }}
    />
  );
  const menu = (
    <MoreMenu
      label={strings.nav.more}
      icon={<Icon name="more" size={18} />}
      iconOnly
      caret={false}
      current={false}
      buttonClassName={[buttons.button, buttons.secondary, buttons.small, styles.square].join(' ')}
      entries={[
        { kind: 'item', key: 'copy', label: t.copy, onSelect: copy },
        ...(inSteps
          ? []
          : [
              {
                kind: 'item' as const,
                key: 'wrap',
                label: t.wrap,
                checked: wrap,
                onSelect: () => {
                  setWrap(!wrap);
                  storeFlag(WRAP_STORAGE_KEY, !wrap);
                },
              },
              {
                kind: 'item' as const,
                key: 'follow',
                label: t.follow,
                checked: follow,
                onSelect: () => {
                  setFollow(!follow);
                },
              },
              // A phone has them behind the sliders.
              ...(inWindow
                ? [
                    { kind: 'separator' as const, key: 'levels' },
                    ...(['warn', 'error'] as const).map((level) => ({
                      kind: 'item' as const,
                      key: level,
                      label: t.levels[level],
                      checked: filter.level === level,
                      onSelect: () => {
                        setFilter((was: Filter) => ({
                          ...was,
                          level: was.level === level ? 'all' : level,
                        }));
                      },
                    })),
                  ]
                : []),
              { kind: 'separator' as const, key: 'separator' },
              { kind: 'item' as const, key: 'clear', label: t.clear, onSelect: clear },
            ]),
      ]}
    />
  );
  const said = copied !== 'no' && (
    <span className={styles.copied} role="status">
      {copyText}
    </span>
  );
  const notices = (offline ||
    (missed > 0 && !inSteps) ||
    (asking && stop === 'running') ||
    (stop === 'overdue' && !stopSent)) && (
    <div className={styles.notices}>
      {asking && stop === 'running' && (
        <Confirm
          label={runs.stopGame}
          text={runs.stopWarning}
          action={runs.stopConfirm}
          cancel={runs.keepPlaying}
          pending={false}
          onYes={() => {
            stopGame('now');
          }}
          onNo={() => {
            setAsking(false);
          }}
        />
      )}
      {stop === 'overdue' && !stopSent && (
        <Confirm
          label={runs.stopGame}
          text={runs.stopOverdue}
          action={runs.stopConfirm}
          cancel={runs.keepWaiting}
          pending={false}
          onYes={() => {
            stopGame('now');
          }}
          onNo={() => {
            stopGame('wait');
          }}
        />
      )}
      {offline && <Notice tone="danger">{t.unreachable}</Notice>}
      {/* The count can grow on every read: shown, not read out each time. */}
      {missed > 0 && !inSteps && (
        <Notice tone="warning" live={false}>
          {t.missed({ count: missed })}
        </Notice>
      )}
    </div>
  );
  // Asked to close, the game may take a while to save the world.
  const closing = stop === 'closing' && <span>{t.gameClosing}</span>;
  const stopButton = stop === 'running' && !stopSent && !asking && (
    <Button
      size="small"
      variant="danger"
      onClick={() => {
        stopGame('save');
      }}
    >
      <Icon name="stop" size={16} />
      {t.stopGame}
    </Button>
  );
  return (
    <div className={inWindow ? styles.shell : styles.screen}>
      {inWindow ? (
        <header className={styles.toolbar}>
          <h1 className={styles.title}>{t.title}</h1>
          {views}
          <div className={styles.actions}>
            {said}
            <Choice
              type="checkbox"
              title={t.onTop}
              checked={onTop}
              onChange={(event) => {
                setOnTop(event.target.checked);
                storeFlag(ON_TOP_STORAGE_KEY, event.target.checked);
              }}
            />
            {/* The game's lines as a link, scrubbed by the core from its own copy. */}
            <Button size="small" onClick={share}>
              <Icon name="link" size={18} />
              {strings.logShare.consoleAction}
            </Button>
            {menu}
          </div>
        </header>
      ) : (
        // A phone's screen: back and the title with the link and ⋯, the two views
        // across the width. No window to keep on top.
        <header className={styles.phoneBar}>
          <div className={styles.phoneTitle}>
            <button
              type="button"
              className={styles.back}
              aria-label={strings.nav.back}
              title={strings.nav.back}
              onClick={onBack}
            >
              <Icon name="back" size={20} mirror />
            </button>
            <h1 className={styles.screenTitle}>{t.title}</h1>
            <Button
              size="small"
              aria-label={strings.logShare.consoleAction}
              title={strings.logShare.consoleAction}
              className={styles.square}
              onClick={share}
            >
              <Icon name="link" size={18} />
            </Button>
            {menu}
          </div>
          {views}
          {said}
        </header>
      )}
      {inSteps && notices}
      {inSteps && (
        <main className={styles.body}>
          <StepsView
            tasks={tasks}
            now={now}
            phone={!inWindow}
            whole={whole}
            onWhole={setWhole}
            onCancel={(task) => {
              ipc.consoleCancelTask(task).catch(() => undefined);
            }}
            onFix={(install) => {
              // A phone's console is in the main window already.
              if (inWindow) ipc.consoleOpenCrash(install).catch(() => undefined);
              else openCrashSheet(install);
            }}
          />
        </main>
      )}
      {inSteps && (stop === 'running' || stop === 'closing') && (
        <footer className={styles.status}>
          {closing}
          {stopButton}
        </footer>
      )}
      {!inSteps && (
        <LinesView
          rows={shown}
          count={log.count}
          filter={filter}
          onFilter={setFilter}
          phone={!inWindow}
          wrap={wrap}
          follow={follow}
          onFollow={setFollow}
          notices={notices}
          footer={
            <>
              {closing}
              {stopButton}
            </>
          }
        />
      )}
      {sharing && (
        <LogShareDialog
          subject={{ type: 'console' }}
          friends={false}
          onClose={() => {
            setSharing(false);
          }}
        />
      )}
    </div>
  );
}
