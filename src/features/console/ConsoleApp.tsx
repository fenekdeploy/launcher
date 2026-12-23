import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Choice } from '../../components/Choice';
import { Confirm } from '../../components/Confirm';
import { Icon } from '../../components/Icon';
import { Notice } from '../../components/Notice';
import { Segmented } from '../../components/Segmented';
import { StateDot } from '../../components/StateDot';
import forms from '../../components/forms.module.css';
import type { ConsoleEntry, ConsoleRun, StopHow } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { direction, LANGUAGE_STORAGE_KEY, storedLanguage, strings } from '../../lib/strings';
import { applyTheme, storedTheme, THEME_STORAGE_KEY } from '../../lib/theme';
import { APPEARANCE_STORAGE_KEY, showAppearance, storedAppearance } from '../themes/apply';
import { useLanguage } from '../../lib/useLanguage';
import { formatDuration } from '../instances/lastRunLine';
import { LogShareDialog } from '../logShare/LogShareDialog';
import { MoreMenu } from '../../app/MoreMenu';
import buttons from '../../components/Button.module.css';
import styles from './ConsoleApp.module.css';
import { estimate, visibleRange } from './visibleRows';

const t = strings.console;
const runs = strings.runs;
/** The window's own choices, kept in this computer's local storage. */
export const WRAP_STORAGE_KEY = 'console.wrap';
export const ON_TOP_STORAGE_KEY = 'console.onTop';

function storedFlag(key: string, fallback: boolean): boolean {
  try {
    const value = window.localStorage.getItem(key);
    return value === null ? fallback : value === 'true';
  } catch {
    return fallback;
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
const NO_HEIGHTS: ReadonlyMap<number, number> = new Map();

/** Where the log is scrolled and how big it is; the same object when nothing moved. */
function readView(element: HTMLElement, was: { top: number; height: number; width: number }) {
  const next = { top: element.scrollTop, height: element.clientHeight, width: element.clientWidth };
  return next.top === was.top && next.height === was.height && next.width === was.width
    ? was
    : next;
}

/** How often the window asks the core for new lines. */
export const POLL_MS = 300;
/** Lines kept in this window; the core keeps the same number. */
const KEEP = 10_000;
/** A full page from the core means more is waiting: ask again at once. */
const CORE_PAGE = 2_000;
/** The longest filter text: it is matched against every kept line on each change. */
const QUERY_MAX_LENGTH = 200;
const MINUTE = 60_000;
/** A longer run time says nothing true: the line leaves it out. */
const LONGEST_RUN_MS = 1000 * 60 * MINUTE;

type SourceFilter = 'all' | 'launcher' | 'game';
type LevelFilter = 'all' | 'warn' | 'error';

function time(at: string): string {
  const date = new Date(at);
  const pad = (n: number, width = 2) => String(n).padStart(width, '0');
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

/** A line as copied: the tag in capitals marks the source in plain text. */
function line(entry: ConsoleEntry): string {
  return `${time(entry.at)} ${t.sourceTag[entry.source]} ${entry.text}`;
}

/**
 * The status line's word on the game the launcher runs now: "Game running for
 * 42 minutes", in whole minutes so it never runs ahead of the clock.
 */
function gameLine(run: ConsoleRun | undefined): string | null {
  if (run === undefined) return null;
  switch (run.state) {
    case 'preflight':
    case 'spawning':
      return t.gameStarting;
    case 'running':
    case 'stopping': {
      // Asked to close; a crash search's run says only that it runs.
      if (run.state === 'stopping' && run.probe !== true) return t.gameClosing;
      const ms = run.runningMs;
      if (typeof ms !== 'number' || !Number.isFinite(ms) || ms < 0 || ms > LONGEST_RUN_MS) {
        return t.gameRunning;
      }
      return t.gameRunningFor({ duration: formatDuration(Math.floor(ms / MINUTE) * MINUTE) });
    }
    default:
      return null;
  }
}

/**
 * The console: launcher journal and game output, live. A window of its own on a
 * computer; on a phone a screen of the main window, with `onBack`.
 */
export function ConsoleApp({ onBack }: { onBack?: () => void } = {}) {
  const inWindow = onBack === undefined;
  const [entries, setEntries] = useState<ConsoleEntry[]>([]);
  const [missed, setMissed] = useState(0);
  const [offline, setOffline] = useState(false);
  // Kept as its words, so a read that changes nothing renders nothing.
  const [game, setGame] = useState<string | null>(null);
  const [source, setSource] = useState<SourceFilter>('all');
  const [level, setLevel] = useState<LevelFilter>('all');
  const [query, setQuery] = useState('');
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
  // A phone: the level and the two switches, shown from the sliders.
  const [options, setOptions] = useState(false);
  const copyTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const list = useRef<HTMLDivElement>(null);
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

  useEffect(() => {
    let stopped = false;
    let after = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      let delay = POLL_MS;
      try {
        const page = await ipc.readConsole(after);
        if (stopped) return;
        after = page.lastSeq;
        setOffline(false);
        setGame(gameLine(page.run));
        const view = stopView(page.run);
        setStop(view);
        // A new state of the game answers the last press.
        setSentOn((sent) => (sent === view ? sent : null));
        if (view === 'none') setAsking(false);
        if (page.missed > 0) setMissed((m) => m + page.missed);
        if (page.entries.length > 0) {
          setEntries((previous) => {
            const next = previous.concat(page.entries);
            return next.length > KEEP ? next.slice(next.length - KEEP) : next;
          });
        }
        if (page.entries.length >= CORE_PAGE) delay = 0;
      } catch {
        if (!stopped) {
          setOffline(true);
          // Without an answer the window cannot know that the game still runs.
          setGame(null);
          setStop('none');
        }
      }
      if (!stopped) timer = setTimeout(() => void tick(), delay);
    };
    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, []);

  const needle = query.trim().toLowerCase();
  const shown = useMemo(
    () =>
      entries.filter(
        (e) =>
          (source === 'all' || e.source === source) &&
          (level === 'all' || (level === 'warn' ? e.level !== 'info' : e.level === 'error')) &&
          (needle === '' || e.text.toLowerCase().includes(needle)),
      ),
    [entries, source, level, needle],
  );

  // Only the lines in view and a margin around them are drawn (up to 10,000 kept lines
  // made 40,000 elements); the rest stand in as two blocks of their measured or guessed
  // height. Heights hold for one wrapping and width of the log: either change measures anew.
  const [view, setView] = useState({ top: 0, height: 0, width: 0 });
  const layout = `${String(wrap)}:${String(view.width)}`;
  const [measured, setMeasured] = useState<{
    layout: string;
    heights: ReadonlyMap<number, number>;
  }>({
    layout,
    heights: new Map(),
  });
  const heights = measured.layout === layout ? measured.heights : NO_HEIGHTS;
  useEffect(() => {
    const element = list.current;
    if (element === null || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      setView((was) => readView(element, was));
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);
  const keys = useMemo(() => shown.map((entry) => entry.seq), [shown]);
  const range = useMemo(
    () => visibleRange(keys, heights, view.top, view.height),
    [keys, heights, view],
  );
  const drawn = useMemo(() => shown.slice(range.start, range.end), [shown, range]);
  // How far the view moves for lines above it measured anew. It moves once the block
  // standing in for those lines has its new height: before that, the browser would clamp
  // the move, and near the end the view would land on the newest line and follow it.
  const shift = useRef(0);
  useLayoutEffect(() => {
    const element = list.current;
    const by = shift.current;
    shift.current = 0;
    if (element !== null && by !== 0 && !follow) element.scrollTop += by;
  }, [heights, follow]);
  useLayoutEffect(() => {
    const element = list.current;
    if (element === null) return;
    const next = new Map(heights);
    let changed = false;
    // A line above the view that turns out taller or shorter than guessed would push the
    // lines being read: the view moves by the same amount, so they stay where they were.
    let above = 0;
    const guess = estimate(heights);
    const top = element.getBoundingClientRect().top;
    for (const row of element.querySelectorAll<HTMLElement>('[data-seq]')) {
      const box = row.getBoundingClientRect();
      const seq = Number(row.dataset['seq']);
      const was = next.get(seq);
      if (box.height > 0 && Number.isFinite(seq) && was !== box.height) {
        next.set(seq, box.height);
        changed = true;
        if (box.bottom <= top) above += box.height - (was ?? guess);
      }
    }
    if (!changed) return;
    // Lines that left the log are forgotten, so the map stays as small as the log.
    if (next.size > keys.length * 2) {
      const kept = new Set(keys);
      for (const seq of next.keys()) if (!kept.has(seq)) next.delete(seq);
    }
    // The lines above the drawn ones that were never measured take the new mean height:
    // they move the lines being read just as much.
    const unmeasured = keys.slice(0, range.start).filter((seq) => !next.has(seq)).length;
    above += unmeasured * (estimate(next) - guess);
    // The view's own top moves in the same render as the heights, so the lines drawn
    // next are the ones the view will show, never a slice above them.
    if (above !== 0 && !follow) {
      shift.current += above;
      setView((was) => ({ ...was, top: Math.max(0, was.top + above) }));
    }
    setMeasured({ layout, heights: next });
  }, [drawn, heights, keys, layout, follow, range.start]);

  // The status line and the notices change the log's height without a new line: the
  // newest line stays in view across those too, and once drawn lines were measured.
  useEffect(() => {
    const element = list.current;
    if (follow && element !== null) element.scrollTop = element.scrollHeight;
  }, [shown, follow, game, offline, missed, heights]);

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

  const copy = () => {
    void navigator.clipboard
      .writeText(shown.map(line).join('\n'))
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
  const levelSelect = (
    <select
      aria-label={t.levelLabel}
      className={forms.select}
      value={level}
      onChange={(event) => {
        setLevel(event.target.value as LevelFilter);
      }}
    >
      {(['all', 'warn', 'error'] as const).map((item) => (
        <option key={item} value={item}>
          {t.levels[item]}
        </option>
      ))}
    </select>
  );
  const search = (
    <div className={styles.search}>
      <Icon name="search" size={16} className={styles.searchIcon} />
      <input
        type="search"
        aria-label={t.search}
        placeholder={t.search}
        className={[forms.input, styles.searchInput].join(' ')}
        maxLength={QUERY_MAX_LENGTH}
        autoComplete="off"
        spellCheck={false}
        value={query}
        onChange={(event) => {
          setQuery(event.target.value.slice(0, QUERY_MAX_LENGTH));
        }}
      />
    </div>
  );
  const wrapChoice = (
    <Choice
      type="checkbox"
      title={t.wrap}
      checked={wrap}
      onChange={(event) => {
        setWrap(event.target.checked);
        storeFlag(WRAP_STORAGE_KEY, event.target.checked);
      }}
    />
  );
  const followChoice = (
    <Choice
      type="checkbox"
      title={t.follow}
      checked={follow}
      onChange={(event) => {
        setFollow(event.target.checked);
      }}
    />
  );
  const copyText = copied === 'yes' ? t.copied : copied === 'failed' ? t.copyFailed : t.copy;
  const share = () => {
    setSharing(true);
  };
  const clear = () => {
    setEntries([]);
    setMissed(0);
  };
  const sources = (
    <Segmented
      label={t.sourceLabel}
      options={(['all', 'launcher', 'game'] as const).map((item) => ({
        value: item,
        label: t.sources[item],
      }))}
      value={source}
      compact={inWindow}
      onChange={setSource}
    />
  );
  return (
    <div className={inWindow ? styles.shell : styles.screen}>
      {inWindow ? (
        <header className={styles.toolbar}>
          <h1 className={styles.title}>{t.title}</h1>
          {sources}
          {levelSelect}
          {search}
          <div className={styles.actions}>
            {wrapChoice}
            <Choice
              type="checkbox"
              title={t.onTop}
              checked={onTop}
              onChange={(event) => {
                setOnTop(event.target.checked);
                storeFlag(ON_TOP_STORAGE_KEY, event.target.checked);
              }}
            />
            {followChoice}
            <Button size="small" onClick={copy}>
              <Icon name="copy" size={18} />
              {copyText}
            </Button>
            {/* The game's lines as a link, scrubbed by the core from its own copy. */}
            <Button size="small" onClick={share}>
              <Icon name="link" size={18} />
              {strings.logShare.consoleAction}
            </Button>
            <Button size="small" onClick={clear}>
              {t.clear}
            </Button>
          </div>
        </header>
      ) : (
        // A phone's screen: back and the title, the sources across the width,
        // the search with what to show behind the sliders and what to do with the lines
        // behind ⋯; no window to keep on top.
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
          </div>
          {sources}
          <div className={styles.phoneRow}>
            {search}
            <Button
              size="small"
              aria-label={t.viewOptions}
              title={t.viewOptions}
              aria-expanded={options}
              className={styles.square}
              onClick={() => {
                setOptions(!options);
              }}
            >
              <Icon name="sliders" size={18} />
            </Button>
            <MoreMenu
              label={strings.nav.more}
              icon={<Icon name="more" size={18} />}
              iconOnly
              caret={false}
              current={false}
              buttonClassName={[
                buttons.button,
                buttons.secondary,
                buttons.small,
                styles.square,
              ].join(' ')}
              entries={[
                { kind: 'item', key: 'copy', label: t.copy, onSelect: copy },
                {
                  kind: 'item',
                  key: 'share',
                  label: strings.logShare.consoleAction,
                  onSelect: share,
                },
                { kind: 'separator', key: 'separator' },
                { kind: 'item', key: 'clear', label: t.clear, onSelect: clear },
              ]}
            />
          </div>
          {options && (
            <div className={styles.phoneOptions}>
              {levelSelect}
              {wrapChoice}
              {followChoice}
            </div>
          )}
          {copied !== 'no' && (
            <p className={styles.copied} role="status">
              {copyText}
            </p>
          )}
        </header>
      )}
      {(offline ||
        missed > 0 ||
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
          {missed > 0 && (
            <Notice tone="warning" live={false}>
              {t.missed({ count: missed })}
            </Notice>
          )}
        </div>
      )}
      {/* Times, Java output and the core's lines read left to right in every language. */}
      <div
        ref={list}
        className={styles.lines}
        data-wrap={wrap ? undefined : 'off'}
        dir="ltr"
        role="log"
        aria-label={t.logLabel}
        aria-live="off"
        tabIndex={0}
        onScroll={(event) => {
          const element = event.currentTarget;
          const atBottom = element.scrollHeight - element.scrollTop - element.clientHeight < 24;
          if (atBottom !== follow) setFollow(atBottom);
          setView((was) =>
            was.top === element.scrollTop
              ? was
              : {
                  top: element.scrollTop,
                  height: element.clientHeight,
                  width: element.clientWidth,
                },
          );
        }}
      >
        {shown.length === 0 && (
          <p className={styles.empty} dir={direction()}>
            {entries.length === 0 ? t.empty : t.noMatch}
          </p>
        )}
        {range.before > 0 && <div aria-hidden="true" style={{ blockSize: range.before }} />}
        {drawn.map((entry) => (
          <div
            key={entry.seq}
            data-seq={entry.seq}
            className={styles.line}
            data-level={entry.level}
            data-source={entry.source}
            data-stderr={entry.stderr === true ? 'true' : undefined}
          >
            <span className={styles.time}>{time(entry.at)}</span>
            <span className={styles.tag}>{t.sources[entry.source]}</span>
            <span className={styles.text}>{entry.text}</span>
          </div>
        ))}
        {range.after > 0 && <div aria-hidden="true" style={{ blockSize: range.after }} />}
      </div>
      {/* Not a live region: the count changes on every read. */}
      <footer className={styles.status}>
        <span>{t.count({ shown: shown.length, total: entries.length })}</span>
        {game !== null && <StateDot tone="busy" label={game} />}
        {stop === 'running' && !stopSent && !asking && (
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
        )}
        <span className={styles.keeps}>{t.keeps({ count: KEEP })}</span>
      </footer>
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
