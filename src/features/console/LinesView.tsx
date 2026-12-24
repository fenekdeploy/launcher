import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Button } from '../../components/Button';
import { Icon } from '../../components/Icon';
import forms from '../../components/forms.module.css';
import { direction, strings } from '../../lib/strings';
import styles from './LinesView.module.css';
import { clock, type Filter, needleOf } from './filter';
import { folded, marksOf, type Row } from './rows';
import { estimate, visibleRange } from './visibleRows';

const t = strings.console;

/** The longest filter text: it is matched against every kept line on each change. */
const QUERY_MAX_LENGTH = 200;
const NO_HEIGHTS: ReadonlyMap<number, number> = new Map();

/** Where the log is scrolled and how big it is; the same object when nothing moved. */
function readView(element: HTMLElement, was: { top: number; height: number; width: number }) {
  const next = { top: element.scrollTop, height: element.clientHeight, width: element.clientWidth };
  return next.top === was.top && next.height === was.height && next.width === was.width
    ? was
    : next;
}

/** How far down the log a row is, by the heights known so far. */
function offsetOf(
  keys: readonly number[],
  heights: ReadonlyMap<number, number>,
  seq: number,
): number {
  const guess = estimate(heights);
  let offset = 0;
  for (const key of keys) {
    if (key === seq) break;
    offset += heights.get(key) ?? guess;
  }
  return offset;
}

/** The height of the log over which a line jumped to shows, as a part of the view. */
const ABOVE = 0.3;

/**
 * "All lines": every line of the launcher and the game, live. A stack, the game's
 * arguments and a line printed again and again are one row each, opened by a press.
 */
export function LinesView({
  rows,
  count,
  filter,
  onFilter,
  phone,
  wrap,
  follow,
  onFollow,
  notices,
  footer,
}: {
  /** The rows the filter lets through. */
  rows: readonly Row[];
  /** Entries kept, the filtered ones too. */
  count: number;
  filter: Filter;
  onFilter: (filter: Filter) => void;
  phone: boolean;
  wrap: boolean;
  follow: boolean;
  onFollow: (follow: boolean) => void;
  notices: ReactNode;
  footer: ReactNode;
}) {
  const list = useRef<HTMLDivElement>(null);
  // A phone: what to show, opened from the sliders.
  const [options, setOptions] = useState(false);
  // Rows a press opened or closed; the others open only for a match inside.
  const [pressed, setPressed] = useState<ReadonlyMap<number, boolean>>(new Map());
  const [current, setCurrent] = useState<number | null>(null);
  const needle = needleOf(filter);

  // Only the rows in view and a margin around them are drawn (up to 10,000 kept lines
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
  const keys = useMemo(() => rows.map((row) => row.seq), [rows]);
  const range = useMemo(
    () => visibleRange(keys, heights, view.top, view.height),
    [keys, heights, view],
  );
  const drawn = useMemo(() => rows.slice(range.start, range.end), [rows, range]);
  // How far the view moves for rows above it measured anew. It moves once the block
  // standing in for those rows has its new height: before that, the browser would clamp
  // the move, and near the end the view would land on the newest line and follow it.
  const shift = useRef(0);
  // The error a press goes to, until the view is there.
  const aim = useRef<number | null>(null);
  // Whether the drawn rows were just measured, so the next render moves them once more.
  const settling = useRef(false);
  // Where this view itself last scrolled to: only the player's own scroll to the end
  // follows the newest line again.
  const moved = useRef<number | null>(null);
  const scrollTo = (element: HTMLElement, top: number) => {
    const was = element.scrollTop;
    element.scrollTop = top;
    if (element.scrollTop !== was) moved.current = element.scrollTop;
  };
  useLayoutEffect(() => {
    const element = list.current;
    const by = shift.current;
    shift.current = 0;
    if (element !== null && by !== 0 && !follow) scrollTo(element, element.scrollTop + by);
  }, [heights, follow]);
  useLayoutEffect(() => {
    const element = list.current;
    if (element === null) return;
    const next = new Map(heights);
    let changed = false;
    // A row above the view that turns out taller or shorter than guessed would push the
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
    settling.current = changed;
    if (!changed) return;
    // Rows that left the log are forgotten, so the map stays as small as the log.
    if (next.size > keys.length * 2) {
      const kept = new Set(keys);
      for (const seq of next.keys()) if (!kept.has(seq)) next.delete(seq);
    }
    // The rows above the drawn ones that were never measured take the new mean height:
    // they move the lines being read just as much.
    const unmeasured = keys.slice(0, range.start).filter((seq) => !next.has(seq)).length;
    above += unmeasured * (estimate(next) - guess);
    // The view's own top moves in the same render as the heights, so the rows drawn
    // next are the ones the view will show, never a slice above them.
    if (above !== 0 && !follow && aim.current === null) {
      shift.current += above;
      setView((was) => ({ ...was, top: Math.max(0, was.top + above) }));
    }
    setMeasured({ layout, heights: next });
  }, [drawn, heights, keys, layout, follow, range.start, pressed, needle]);

  // The notices and the footer change the log's height without a new line: the newest
  // line stays in view across those too, and once drawn rows were measured.
  useEffect(() => {
    const element = list.current;
    if (follow && element !== null) element.scrollTop = element.scrollHeight;
  }, [rows, follow, heights, view.height]);

  // Errors, one press each: the view goes near the row by the heights known so far, then
  // closer with every row drawn and measured on the way, until it stays.
  const errors = useMemo(
    () => rows.filter((row) => row.level === 'error').map((row) => row.seq),
    [rows],
  );
  useLayoutEffect(() => {
    const element = list.current;
    const seq = aim.current;
    if (element === null || seq === null) return;
    // Filtered out or dropped on the way: there is nowhere to go.
    if (!keys.includes(seq)) {
      aim.current = null;
      return;
    }
    const row = element.querySelector<HTMLElement>(`[data-seq="${String(seq)}"]`);
    const was = element.scrollTop;
    const offset =
      row === null
        ? offsetOf(keys, heights, seq)
        : was + row.getBoundingClientRect().top - element.getBoundingClientRect().top;
    scrollTo(element, Math.round(offset - element.clientHeight * ABOVE));
    if (!settling.current && Math.abs(element.scrollTop - was) <= 1) aim.current = null;
    // The scroll event draws the rows there and comes back here.
  }, [drawn, heights, keys, current]);
  const jump = (step: 1 | -1) => {
    if (errors.length === 0) return;
    const from = current === null ? -1 : errors.indexOf(current);
    // The first press up goes to the newest error, down to the oldest.
    const to = from === -1 ? (step === 1 ? 0 : -1) : (from + step) % errors.length;
    const seq = errors.at(to) as number;
    aim.current = seq;
    onFollow(false);
    setCurrent(seq);
    // One error alone is jumped to again after a scroll away.
    setView((was) => ({ ...was }));
  };
  const marks = useMemo(() => {
    const guess = estimate(heights);
    return marksOf(rows, (seq) => heights.get(seq) ?? guess);
  }, [rows, heights]);

  const sources = (
    <select
      aria-label={t.sourceLabel}
      className={[forms.select, styles.select].join(' ')}
      value={filter.source}
      onChange={(event) => {
        onFilter({ ...filter, source: event.target.value as Filter['source'] });
      }}
    >
      {(['all', 'launcher', 'game'] as const).map((item) => (
        <option key={item} value={item}>
          {t.sources[item]}
        </option>
      ))}
    </select>
  );
  const jumps = errors.length > 0 && (
    <span className={styles.jump}>
      {t.task.errors({ count: errors.length })}
      <Button
        size="small"
        className={styles.square}
        aria-label={t.lines.previousError}
        title={t.lines.previousError}
        onClick={() => {
          jump(-1);
        }}
      >
        <Icon name="up" size={16} />
      </Button>
      <Button
        size="small"
        className={styles.square}
        aria-label={t.lines.nextError}
        title={t.lines.nextError}
        onClick={() => {
          jump(1);
        }}
      >
        <Icon name="down" size={16} />
      </Button>
    </span>
  );
  const shown = useMemo(() => rows.reduce((sum, row) => sum + row.entries.length, 0), [rows]);
  return (
    <div className={[styles.view, phone && styles.phone].filter(Boolean).join(' ')}>
      <div className={styles.filters}>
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
            value={filter.query}
            onChange={(event) => {
              onFilter({ ...filter, query: event.target.value.slice(0, QUERY_MAX_LENGTH) });
            }}
          />
        </div>
        {phone ? (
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
        ) : (
          <>
            {sources}
            {jumps}
          </>
        )}
        {phone && options && (
          <div className={styles.options}>
            {sources}
            <select
              aria-label={t.levelLabel}
              className={[forms.select, styles.select].join(' ')}
              value={filter.level}
              onChange={(event) => {
                onFilter({ ...filter, level: event.target.value as Filter['level'] });
              }}
            >
              {(['all', 'warn', 'error'] as const).map((item) => (
                <option key={item} value={item}>
                  {t.levels[item]}
                </option>
              ))}
            </select>
          </div>
        )}
      </div>
      {notices}
      {/* Times, Java output and the core's lines read left to right in every language. */}
      <div className={styles.log} dir="ltr">
        <div
          ref={list}
          className={styles.lines}
          data-wrap={wrap ? undefined : 'off'}
          role="log"
          aria-label={t.logLabel}
          aria-live="off"
          tabIndex={0}
          onScroll={(event) => {
            const element = event.currentTarget;
            const atBottom = element.scrollHeight - element.scrollTop - element.clientHeight < 24;
            const own = moved.current === element.scrollTop;
            moved.current = null;
            if (!own && atBottom !== follow) onFollow(atBottom);
            setView((was) => (was.top === element.scrollTop ? was : readView(element, was)));
          }}
        >
          {rows.length === 0 && (
            <p className={styles.empty} dir={direction()}>
              {count === 0 ? t.empty : t.noMatch}
            </p>
          )}
          {range.before > 0 && <div aria-hidden="true" style={{ blockSize: range.before }} />}
          {drawn.map((row) => {
            const { head, rest, hidden } = folded(row, clock);
            const open =
              pressed.get(row.seq) ??
              (row.times === 1 &&
                needle !== '' &&
                !head.toLowerCase().includes(needle) &&
                rest.toLowerCase().includes(needle));
            return (
              <div
                key={row.seq}
                data-seq={row.seq}
                className={styles.line}
                data-level={row.level}
                data-source={row.first.source}
                data-stderr={row.first.stderr === true ? 'true' : undefined}
                aria-current={row.seq === current ? 'true' : undefined}
              >
                {!phone && (
                  <>
                    <span className={styles.time}>{clock(row.first.at)}</span>
                    <span className={styles.tag}>{t.sources[row.first.source]}</span>
                  </>
                )}
                <div className={styles.text}>
                  <span dir={row.first.said === undefined ? undefined : 'auto'}>{head}</span>
                  {hidden > 0 && (
                    <button
                      type="button"
                      className={styles.fold}
                      aria-expanded={open}
                      dir={direction()}
                      onClick={() => {
                        // What was opened stays where it is.
                        onFollow(false);
                        setPressed((was) => new Map(was).set(row.seq, !open));
                      }}
                    >
                      <Icon name={open ? 'up' : 'chevr'} size={12} mirror={!open} />
                      {open
                        ? t.lines.fold
                        : row.times > 1
                          ? t.lines.times({ count: row.times })
                          : row.first.said === undefined
                            ? t.lines.more({ count: hidden })
                            : t.lines.total({ count: hidden })}
                    </button>
                  )}
                  {open && <div className={styles.rest}>{rest}</div>}
                </div>
              </div>
            );
          })}
          {range.after > 0 && <div aria-hidden="true" style={{ blockSize: range.after }} />}
        </div>
        <div className={styles.marks} aria-hidden="true">
          {marks.map((mark) => (
            <span
              key={mark.at}
              data-level={mark.level}
              style={{ insetBlockStart: `${String(mark.at)}%` }}
            />
          ))}
        </div>
      </div>
      {/* Not a live region: the count changes on every read. */}
      <footer className={styles.status}>
        {phone && jumps ? (
          jumps
        ) : (
          <span>
            {shown === count ? t.lines.total({ count }) : t.count({ shown, total: count })}
          </span>
        )}
        {footer}
      </footer>
    </div>
  );
}
