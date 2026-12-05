import { beforeEach, describe, expect, it } from 'vitest';
import type { AppSnapshot, CrashDiagnosis, RunSummary } from '../lib/contracts';
import { instanceFixture, snapshotFixture } from '../test/fixtures';
import { crashToShow, markCrashShown } from './crashLanding';
import { startViewOf } from './navigation';

const diagnosis: CrashDiagnosis = {
  kind: 'out_of_memory',
  details: {},
  evidence: [],
  suspects: [],
  report: null,
  actions: [],
  notes: [],
};

function run(overrides: Partial<RunSummary> = {}): RunSummary {
  return {
    runId: 'run-1',
    kind: 'game',
    instanceId: 'i-1',
    state: 'failed',
    startedAt: '2026-12-05T06:00:00Z',
    endedAt: '2026-12-05T06:10:00Z',
    exitCode: 1,
    durationMs: 600_000,
    drainTimedOut: false,
    outputTail: [],
    outputLinesDropped: 0,
    loggingDegraded: false,
    error: null,
    signal: null,
    diagnosis,
    server: null,
    ...overrides,
  };
}

function after(lastRun: RunSummary | null, more: Partial<AppSnapshot> = {}): AppSnapshot {
  return snapshotFixture({
    instances: [instanceFixture({ id: 'i-1' })],
    lastRun,
    ...more,
    settings: { ...snapshotFixture().settings, startView: 'feed' },
  });
}

describe('crash landing', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('opens the crashed installation instead of the start screen, once', () => {
    const snapshot = after(run());
    expect(crashToShow(snapshot)).toEqual({ runId: 'run-1', instanceId: 'i-1' });
    expect(startViewOf(snapshot)).toBe('home');
    markCrashShown('run-1');
    expect(crashToShow(snapshot)).toBeNull();
    expect(startViewOf(snapshot)).toBe('feed');
    // The next crash is shown again.
    expect(crashToShow(after(run({ runId: 'run-2' })))?.runId).toBe('run-2');
  });

  it('leaves runs that did not crash, searches and gone installations alone', () => {
    expect(crashToShow(after(null))).toBeNull();
    expect(crashToShow(after(run({ diagnosis: null, state: 'exited' })))).toBeNull();
    expect(crashToShow(after(run({ probe: { armed: true, menu: false } })))).toBeNull();
    expect(crashToShow(after(run({ kind: 'lifecycle_test' })))).toBeNull();
    expect(crashToShow(after(run({ instanceId: 'gone' })))).toBeNull();
    expect(crashToShow(after(run(), { currentRun: run({ runId: 'run-2' }) }))).toBeNull();
  });
});
