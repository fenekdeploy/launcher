import { describe, expect, it } from 'vitest';
import type { ConsoleEntry } from '../../lib/contracts';
import { isolate } from '../../lib/strings';
import { EVERYTHING, filtered } from './filter';
import { folded, grown, holds, type Log, marksOf, NO_LINES, type Row } from './rows';

const at = '2026-12-23T12:00:00.000Z';
let seq = 0;
function entry(text: string, more: Partial<ConsoleEntry> = {}): ConsoleEntry {
  seq += 1;
  return { seq, at, source: 'game', level: 'info', text, ...more };
}
const rowsOf = (...entries: ConsoleEntry[]) => grown(NO_LINES, entries, 10_000).rows;
const only = (rows: readonly Row[]): Row => {
  expect(rows).toHaveLength(1);
  return rows[0] as Row;
};
const clock = () => '12:00:00';

describe('the rows of "All lines"', () => {
  it('makes one row of a line printed again and again, across reads too', () => {
    const first = grown(NO_LINES, [entry('a'), entry('tick'), entry('tick')], 100);
    const next = grown(first, [entry('tick'), entry('b'), entry('tick')], 100);
    expect(next.rows.map((row) => [row.first.text, row.times])).toEqual([
      ['a', 1],
      ['tick', 3],
      ['b', 1],
      ['tick', 1],
    ]);
    expect(next.count).toBe(6);
    // The rows of the last read are as they were: React compares them.
    expect(first.rows[1]?.times).toBe(2);
    expect(first.rows[1]?.entries).toHaveLength(2);
    // Another source or level is another line.
    expect(
      rowsOf(entry('x'), entry('x', { level: 'warn' }), entry('x', { source: 'launcher' })),
    ).toHaveLength(3);
    const repeated = folded(next.rows[1] as Row, clock);
    expect(repeated.head).toBe('tick');
    expect(repeated.rest.split('\n')).toEqual(Array(3).fill('12:00:00 tick'));
  });

  it('folds a stack into the error it belongs to, as one entry or many', () => {
    const lines = [
      '[main/ERROR]: Loading failed',
      'java.lang.IllegalStateException: no',
      '\tat a.B.c(B.java:1)',
      '\tat a.B.d(B.java:2)',
      'Caused by: java.io.IOException: gone',
      '\t... 2 more',
    ];
    const many = only(
      rowsOf(...lines.map((text, i) => entry(text, { level: i === 0 ? 'error' : 'info' }))),
    );
    const one = only(rowsOf(entry(lines.join('\n'), { level: 'error' })));
    for (const row of [many, one]) {
      const { head, rest, hidden } = folded(row, clock);
      expect(row.level).toBe('error');
      expect(head).toBe(lines[0]);
      expect(rest.split('\n')).toEqual(lines.slice(1));
      expect(hidden).toBe(5);
    }
    // A thrown error's name in an ordinary log is a line of its own.
    expect(rowsOf(entry('fine'), entry('java.io.IOException: x'))).toHaveLength(2);
    // The launcher's line never takes the game's stack.
    expect(
      rowsOf(
        entry('failed', { source: 'launcher', level: 'error' }),
        entry('\tat a.B.c(B.java:1)'),
      ),
    ).toHaveLength(2);
  });

  it('takes the highest level of its lines, and leaves short entries whole', () => {
    expect(only(rowsOf(entry('a'), entry('  b', { level: 'warn' }))).level).toBe('warn');
    expect(folded(only(rowsOf(entry('a\nb\nc\nd'))), clock)).toEqual({
      head: 'a\nb\nc\nd',
      rest: '',
      hidden: 0,
    });
    expect(folded(only(rowsOf(entry('a\nb\nc\nd\ne'))), clock)).toEqual({
      head: 'a\nb\nc',
      rest: 'd\ne',
      hidden: 2,
    });
  });

  it('takes a thread dump for no error, and an empty line for no row', () => {
    const rows = rowsOf(
      entry('"main" #1 prio=5'),
      entry('   java.lang.Thread.State: RUNNABLE'),
      entry('\tat java.lang.Object.wait(Object.java:1)', { level: 'error' }),
      entry(''),
      entry('"GC Thread#0" runnable'),
      entry(''),
    );
    expect(rows.map((row) => [row.first.text, row.level])).toEqual([
      ['"main" #1 prio=5', 'info'],
      ['"GC Thread#0" runnable', 'info'],
    ]);
    expect(folded(rows[1] as Row, clock)).toEqual({
      head: '"GC Thread#0" runnable',
      rest: '',
      hidden: 0,
    });
  });

  it('keeps no more entries than asked, whatever they are', () => {
    let log: Log = NO_LINES;
    for (let i = 0; i < 40; i += 1) {
      const kind = i % 3;
      log = grown(
        log,
        Array.from({ length: 100 }, (_, n) =>
          entry(kind === 0 ? 'same' : kind === 1 ? `  in ${String(n)}` : `line ${String(n)}`),
        ),
        1500,
      );
      expect(log.count).toBeLessThanOrEqual(1500);
      expect(log.rows.reduce((sum, row) => sum + row.entries.length, 0)).toBe(log.count);
    }
    expect(log.count).toBeGreaterThan(400);
    // One line for good is still shown.
    const same = Array.from({ length: 5000 }, () => entry('same'));
    expect(grown(NO_LINES, same, 1500).count).toBeGreaterThan(0);
  });

  it('says the launcher’s own lines in the player’s words, the original under an error', () => {
    const args = only(
      rowsOf(
        entry('Command line:\n-Xmx6G\n-cp x', { source: 'launcher', said: { what: 'arguments' } }),
      ),
    );
    expect(folded(args, clock)).toEqual({
      head: 'Launch arguments',
      rest: '-Xmx6G\n-cp x',
      hidden: 2,
    });
    const text = 'install lab: failed';
    const failed = only(
      rowsOf(
        entry(text, {
          source: 'launcher',
          level: 'error',
          said: {
            what: 'finished',
            kind: 'install',
            outcome: 'failed',
            name: 'Lab',
            files: 0,
            bytes: 0,
          },
        }),
      ),
    );
    expect(folded(failed, clock)).toEqual({
      head: `Couldn’t install “${isolate('Lab')}”.`,
      rest: text,
      hidden: 1,
    });
    expect(holds(failed, 'couldn’t install')).toBe(true);
    expect(holds(failed, 'install lab')).toBe(true);
  });

  it('filters whole rows by source, level and words inside a fold', () => {
    const rows = rowsOf(
      entry('Boom', { level: 'error' }),
      entry('\tat deep.Inside.run(X.java:1)'),
      entry('careful', { level: 'warn' }),
      entry('hello', { source: 'launcher' }),
    );
    const texts = (filter: Partial<typeof EVERYTHING>) =>
      filtered(rows, { ...EVERYTHING, ...filter }).map((row) => row.first.text);
    expect(texts({})).toEqual(['Boom', 'careful', 'hello']);
    expect(texts({ level: 'warn' })).toEqual(['Boom', 'careful']);
    expect(texts({ level: 'error' })).toEqual(['Boom']);
    expect(texts({ source: 'launcher' })).toEqual(['hello']);
    expect(texts({ query: ' DEEP.inside ' })).toEqual(['Boom']);
  });

  it('marks errors and warnings by their place, an error over a warning', () => {
    const rows = rowsOf(
      entry('a'),
      entry('b', { level: 'warn' }),
      entry('c'),
      entry('d', { level: 'error' }),
    );
    expect(marksOf(rows, () => 20)).toEqual([
      { at: 25, level: 'warn' },
      { at: 75, level: 'error' },
    ]);
    const close = rowsOf(
      ...Array.from({ length: 5000 }, (_, i) =>
        entry(String(i), { level: i % 2 === 0 ? 'warn' : 'error' }),
      ),
    );
    const marks = marksOf(close, () => 20);
    expect(marks).toHaveLength(200);
    expect(marks.every((mark) => mark.level === 'error')).toBe(true);
    expect(marksOf(rows, () => 0).every((mark) => mark.at === 0)).toBe(true);
  });
});
