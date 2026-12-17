import { describe, expect, it } from 'vitest';
import type { RunSummary, StartupProgress } from '../lib/contracts';
import { clock, QUIET_MS, startingRun, startView } from './startView';

const START = Date.parse('2026-12-16T10:00:00Z');

function run(startup?: StartupProgress, more: Partial<RunSummary> = {}): RunSummary {
  return {
    runId: 'r1',
    kind: 'game',
    instanceId: 'i1',
    state: 'running',
    startedAt: new Date(START).toISOString(),
    endedAt: null,
    exitCode: null,
    durationMs: null,
    drainTimedOut: false,
    outputTail: [],
    outputLinesDropped: 0,
    error: null,
    ...(startup !== undefined ? { startup } : {}),
    ...more,
  } as RunSummary;
}

describe('the start in the launch bar', () => {
  it('is shown for the installation’s game until its window opens', () => {
    expect(startingRun(run(), 'i1')).toBe(true);
    expect(startingRun(run(undefined, { state: 'preflight' }), 'i1')).toBe(true);
    expect(startingRun(run(), 'other')).toBe(false);
    expect(startingRun(run(undefined, { windowOpened: true }), 'i1')).toBe(false);
    expect(startingRun(run(undefined, { runningCommand: true }), 'i1')).toBe(false);
    expect(startingRun(run(undefined, { probe: { armed: true, menu: false } }), 'i1')).toBe(false);
    expect(startingRun(run(undefined, { state: 'failed' }), 'i1')).toBe(false);
    expect(startingRun(null, 'i1')).toBe(false);
  });

  it('checks the installation first, with no progress to compare with', () => {
    const v = startView(run(undefined, { state: 'preflight' }), true, START + 1500);
    expect(v.current).toBe('check');
    expect(v.percent).toBeNull();
    expect(v.quiet).toBe(false);
    expect(v.steps.map((s) => [s.id, s.state])).toEqual([
      ['check', 'now'],
      ['java', 'later'],
      ['loader', 'later'],
      ['window', 'later'],
    ]);
  });

  it('times each done step and counts the loader’s mods', () => {
    const v = startView(
      run({
        spawnedMs: 1600,
        firstLineMs: 2500,
        mods: 150,
        modsMs: 3300,
        lines: 120,
        lastLineMs: 9000,
      }),
      true,
      START + 10_000,
    );
    expect(v.current).toBe('mods');
    expect(v.steps).toEqual([
      { id: 'check', state: 'done', ms: 1600 },
      { id: 'java', state: 'done', ms: 900 },
      { id: 'loader', state: 'done', ms: 800 },
      { id: 'mods', state: 'now', ms: 6700 },
      { id: 'window', state: 'later', ms: null },
    ]);
  });

  it('loads the game without a loader', () => {
    const v = startView(run({ spawnedMs: 500, firstLineMs: 900, lines: 3 }), false, START + 2000);
    expect(v.steps.map((s) => s.id)).toEqual(['check', 'java', 'game', 'window']);
    expect(v.current).toBe('game');
  });

  it('goes by the last start’s lines or time, whichever is further, and never to the end', () => {
    const before = { ms: 16_000, lines: 248 };
    // Faster than last time by lines.
    expect(
      startView(
        run({ spawnedMs: 1, firstLineMs: 2, lines: 124, lastLineMs: 3900, before }),
        true,
        START + 4000,
      ).percent,
    ).toBe(50);
    // Slower: the time moves it on.
    expect(
      startView(
        run({ spawnedMs: 1, firstLineMs: 2, lines: 10, lastLineMs: 7900, before }),
        true,
        START + 8000,
      ).percent,
    ).toBe(50);
    expect(startView(run({ spawnedMs: 1, lines: 0, before }), true, START + 60_000).percent).toBe(
      95,
    );
  });

  it('says the game is thinking after a long silence', () => {
    const s = { spawnedMs: 1000, firstLineMs: 2000, lines: 5, lastLineMs: 5000 };
    expect(startView(run(s), true, START + 5000 + QUIET_MS - 1).quiet).toBe(false);
    expect(startView(run(s), true, START + 5000 + QUIET_MS).quiet).toBe(true);
    // Java not started yet counts from the game's start.
    expect(startView(run({ spawnedMs: 1000, lines: 0 }), true, START + 1000 + QUIET_MS).quiet).toBe(
      true,
    );
  });

  it('writes minutes and seconds', () => {
    expect(clock(0)).toBe('0:00');
    expect(clock(47_900)).toBe('0:47');
    expect(clock(102_000)).toBe('1:42');
  });
});
