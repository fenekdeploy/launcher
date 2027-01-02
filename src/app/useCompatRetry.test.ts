import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { AppSnapshot, CrashDiagnosis, RunSummary } from '../lib/contracts';
import { snapshotFixture } from '../test/fixtures';
import { useCompatRetry } from './useCompatRetry';

const failed: CrashDiagnosis = {
  kind: 'opengl_unsupported',
  details: {},
  evidence: [],
  suspects: [],
  report: null,
  actions: ['compat_mode'],
  notes: [],
  fix: { compat: 'software', compatRetry: true },
};

function ended(runId: string, at: Date, diagnosis: CrashDiagnosis | null = failed): RunSummary {
  return {
    runId,
    kind: 'game',
    instanceId: 'i-1',
    state: 'failed',
    startedAt: at.toISOString(),
    endedAt: at.toISOString(),
    exitCode: 1,
    durationMs: 1000,
    drainTimedOut: false,
    outputTail: [],
    outputLinesDropped: 0,
    loggingDegraded: false,
    error: null,
    signal: null,
    diagnosis,
    server: null,
  };
}

describe('useCompatRetry', () => {
  it('starts the game again once for a run whose fast driver failed', () => {
    const plays: string[] = [];
    const play = (id: string) => {
      plays.push(id);
    };
    // Far ahead: a busy machine may take seconds to render the window first.
    const later = new Date(Date.now() + 60_000);
    const { rerender } = renderHook(
      ({ s }: { s: AppSnapshot }) => {
        useCompatRetry(s, play);
      },
      {
        initialProps: { s: snapshotFixture({ lastRun: null, currentRun: null }) },
      },
    );
    expect(plays).toEqual([]);
    const crashed = snapshotFixture({ lastRun: ended('run-1', later), currentRun: null });
    rerender({ s: crashed });
    expect(plays).toEqual(['i-1']);
    // The same run again, or while a game runs: nothing more.
    rerender({ s: { ...crashed } });
    rerender({ s: { ...crashed, currentRun: ended('run-2', later, null) } });
    rerender({ s: { ...crashed } });
    expect(plays).toEqual(['i-1']);
    // LLVMpipe failed too: no third start (the core marks no retry).
    const soft = { ...failed, fix: {} };
    rerender({ s: snapshotFixture({ lastRun: ended('run-2', later, soft), currentRun: null }) });
    expect(plays).toEqual(['i-1']);
  });

  it('never starts a game for a crash kept from before the window opened', () => {
    const plays: string[] = [];
    renderHook(() => {
      useCompatRetry(
        snapshotFixture({ lastRun: ended('old', new Date(Date.now() - 60_000)), currentRun: null }),
        (id) => {
          plays.push(id);
        },
      );
    });
    expect(plays).toEqual([]);
  });

  it("starts a phone's game again once after Vulkan crashed or stayed black", () => {
    const plays: string[] = [];
    const later = new Date(Date.now() + 60_000);
    const { rerender } = renderHook(
      ({ s }: { s: AppSnapshot }) => {
        useCompatRetry(s, (id) => {
          plays.push(id);
        });
      },
      { initialProps: { s: snapshotFixture({ lastRun: null, currentRun: null }) } },
    );
    const black = {
      ...ended('run-1', later, null),
      state: 'stopped' as const,
      graphicsRetry: true,
    };
    rerender({ s: snapshotFixture({ lastRun: black, currentRun: null }) });
    rerender({ s: snapshotFixture({ lastRun: { ...black }, currentRun: null }) });
    expect(plays).toEqual(['i-1']);
    // The game that started again ended: no third start.
    const restarted = { ...ended('run-2', later, null), graphicsRestarted: true };
    rerender({ s: snapshotFixture({ lastRun: restarted, currentRun: null }) });
    expect(plays).toEqual(['i-1']);
  });
});
