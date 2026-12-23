import type { ConsoleEntry } from '../../lib/contracts';
import { THROWN } from '../../lib/logLines';
import { saidText } from './said';

/** An entry longer than this is folded, to this many lines of its own words at most. */
const WHOLE_LINES = 4;
const HEAD_LINES = 3;
/** The most entries one row takes: a fold stays quick to open. */
const ROW_ENTRIES = 1000;

/**
 * A row of "All lines": an entry with what belongs to it (a stack, the game's
 * arguments), or one printed several times in a row.
 */
export interface Row {
  /** Its first entry's number: the row's own. */
  seq: number;
  /** Never empty. */
  entries: readonly ConsoleEntry[];
  first: ConsoleEntry;
  /** More than one: the same entry again and again. */
  times: number;
  /** The highest of its entries. */
  level: ConsoleEntry['level'];
}

/** The kept rows, and how many entries they hold. */
export interface Log {
  rows: readonly Row[];
  count: number;
}

export const NO_LINES: Log = { rows: [], count: 0 };

const RANK = { info: 0, warn: 1, error: 2 } as const;

/** A stack's frame. Under a line that is no error (a thread dump) it is no error either. */
const FRAME = /^\s+(?:at |- |\.\.\. \d)/;

/** An entry that goes on with the row above: empty, indented, or a thrown error under one. */
function goesOn(entry: ConsoleEntry, row: Row): boolean {
  if (row.times > 1 || row.first.source !== entry.source) return false;
  return /^(?:[ \t]|$)/.test(entry.text) || (row.level === 'error' && THROWN.test(entry.text));
}

function sameAgain(entry: ConsoleEntry, row: Row): boolean {
  return (
    row.entries.length === row.times &&
    row.first.source === entry.source &&
    row.first.level === entry.level &&
    row.first.text === entry.text
  );
}

/** The log with new entries at its end and no more than `keep` of them in all. */
export function grown(log: Log, entries: readonly ConsoleEntry[], keep: number): Log {
  if (entries.length === 0) return log;
  const rows = log.rows.slice();
  let count = log.count + entries.length;
  // Rows already shown are never changed in place: the last one is copied before it grows.
  let own: { row: Row; entries: ConsoleEntry[] } | null = null;
  for (const entry of entries) {
    const last = rows.at(-1);
    const again = last !== undefined && sameAgain(entry, last);
    if (
      last === undefined ||
      last.entries.length >= ROW_ENTRIES ||
      !(again || goesOn(entry, last))
    ) {
      rows.push({ seq: entry.seq, entries: [entry], first: entry, times: 1, level: entry.level });
      own = null;
      continue;
    }
    if (own === null) {
      const copy = last.entries.slice();
      own = { row: { ...last, entries: copy }, entries: copy };
      rows[rows.length - 1] = own.row;
    }
    own.entries.push(entry);
    if (again) own.row.times += 1;
    else if (RANK[entry.level] > RANK[own.row.level] && !FRAME.test(entry.text))
      own.row.level = entry.level;
  }
  let gone = 0;
  while (count > keep && gone < rows.length) {
    count -= rows[gone]?.entries.length ?? 0;
    gone += 1;
  }
  return { rows: gone === 0 ? rows : rows.slice(gone), count };
}

/** What a row shows folded, and what a press opens under it. */
export interface Folded {
  head: string;
  rest: string;
  /** Lines in `rest`. */
  hidden: number;
}

const goesOnLine = (line: string) => /^\s/.test(line) || THROWN.test(line);

export function folded(row: Row, clock: (at: string) => string): Folded {
  const { said } = row.first;
  if (row.times > 1) {
    return {
      head: said === undefined ? row.first.text : saidText(said),
      rest: row.entries.map((entry) => `${clock(entry.at)} ${entry.text}`).join('\n'),
      hidden: row.times,
    };
  }
  const lines = row.entries.flatMap((entry) => entry.text.split('\n'));
  while (lines.length > 1 && lines.at(-1)?.trim() === '') lines.pop();
  if (said !== undefined) {
    // An error keeps its own words under it, for a report.
    const under = said.what === 'arguments' ? lines.slice(1) : row.level === 'error' ? lines : [];
    return { head: saidText(said), rest: under.join('\n'), hidden: under.length };
  }
  if (lines.length <= WHOLE_LINES) return { head: lines.join('\n'), rest: '', hidden: 0 };
  let kept = 1;
  while (kept < HEAD_LINES && !goesOnLine(lines[kept] ?? '')) kept += 1;
  const under = lines.slice(kept);
  return { head: lines.slice(0, kept).join('\n'), rest: under.join('\n'), hidden: under.length };
}

/** Whether a row holds the words looked for (in lower case), folded or not. */
export function holds(row: Row, needle: string): boolean {
  return (
    row.entries.some((entry) => entry.text.toLowerCase().includes(needle)) ||
    (row.first.said !== undefined && saidText(row.first.said).toLowerCase().includes(needle))
  );
}

/** A mark beside the log: where in it, in percent, and what is there. */
export interface Mark {
  at: number;
  level: 'warn' | 'error';
}

/** More of them would lie on one another. */
const MARKS = 200;

/** The warnings and errors of the log by their place in it, an error over a warning. */
export function marksOf(rows: readonly Row[], height: (seq: number) => number): Mark[] {
  let total = 0;
  const found: { offset: number; level: Mark['level'] }[] = [];
  for (const row of rows) {
    if (row.level !== 'info') found.push({ offset: total, level: row.level });
    total += height(row.seq);
  }
  const marks = new Map<number, Mark['level']>();
  for (const { offset, level } of found) {
    const place = total > 0 ? Math.floor((offset / total) * MARKS) : 0;
    if (level === 'error' || !marks.has(place)) marks.set(place, level);
  }
  return [...marks].map(([place, level]) => ({ at: (place / MARKS) * 100, level }));
}
