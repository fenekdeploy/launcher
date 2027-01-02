import { act, fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RunSummary, StartupProgress } from '../lib/contracts';
import { instanceFixture, snapshotFixture } from '../test/fixtures';
import { LaunchBar } from './LaunchBar';

const instance = instanceFixture({
  health: 'ready',
  loader: { kind: 'fabric', version: '0.16.9' },
});

/** The bar `ago` ms after Play, with what the game has said so far. */
function show(ago: number, startup?: StartupProgress, withLoader = true) {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    // The start is never over: Stop keeps saying it stops.
    return cmd === 'stop_game' ? new Promise(() => undefined) : null;
  });
  const own = withLoader ? instance : { ...instance, loader: null };
  const run: RunSummary = {
    runId: 'r1',
    kind: 'game',
    instanceId: own.id,
    state: startup?.spawnedMs === undefined ? 'preflight' : 'running',
    startedAt: new Date(Date.now() - ago).toISOString(),
    endedAt: null,
    exitCode: null,
    durationMs: null,
    drainTimedOut: false,
    outputTail: [],
    outputLinesDropped: 0,
    error: null,
    loggingDegraded: false,
    signal: null,
    diagnosis: null,
    server: null,
    windowOpened: false,
    ...(startup === undefined ? {} : { startup }),
  };
  const onOpenConsole = vi.fn();
  render(
    <LaunchBar
      snapshot={snapshotFixture({
        instances: [own],
        settings: { ...snapshotFixture().settings, selectedInstanceId: own.id },
        currentRun: run,
      })}
      onOpenConsole={onOpenConsole}
    />,
  );
  return { calls, onOpenConsole };
}

const strip = () => screen.getByRole('button', { expanded: false });
const steps = () => screen.getByRole('region', { name: 'Launch progress' });

describe('LaunchProgress', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it.each<[string, number, StartupProgress | undefined, boolean, string]>([
    ['the checks', 1_000, undefined, true, 'Checking the installation'],
    ['Java', 4_000, { spawnedMs: 3_000, lines: 0 }, true, 'Starting Java'],
    [
      'the loader',
      7_000,
      { spawnedMs: 3_000, firstLineMs: 5_000, lastLineMs: 6_000, lines: 9 },
      true,
      'Loading Fabric',
    ],
    [
      'the mods',
      30_000,
      {
        spawnedMs: 3_000,
        firstLineMs: 5_000,
        mods: 150,
        modsMs: 8_000,
        lastLineMs: 29_000,
        lines: 400,
        before: { ms: 65_000, lines: 900 },
      },
      true,
      '150 mods',
    ],
    [
      'the game without a loader',
      9_000,
      { spawnedMs: 3_000, firstLineMs: 5_000, lastLineMs: 8_000, lines: 20 },
      false,
      'Loading the game',
    ],
  ])('shows the step going on and all of them on a press: %s', (_, ago, startup, loader, said) => {
    show(ago, startup, loader);
    fireEvent.click(strip());
    expect(steps()).toHaveTextContent(said);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('region', { name: 'Launch progress' })).toBeNull();
  });

  it('says the first start takes longer, and opens the console', () => {
    const { onOpenConsole } = show(20_000, {
      spawnedMs: 3_000,
      firstLineMs: 5_000,
      lastLineMs: 19_000,
      lines: 30,
      firstStart: true,
    });
    fireEvent.click(strip());
    expect(steps()).toHaveTextContent('Fabric is getting the mods ready');
    fireEvent.click(screen.getByRole('button', { name: 'Console' }));
    expect(onOpenConsole).toHaveBeenCalled();
  });

  it('says so when the game has been quiet for long, and stops the start once', async () => {
    const { calls } = show(60_000, {
      spawnedMs: 3_000,
      firstLineMs: 5_000,
      lastLineMs: 10_000,
      lines: 30,
      before: { ms: 40_000, lines: 300 },
    });
    expect(screen.getByRole('status')).toHaveTextContent('The game is thinking');
    fireEvent.click(strip());
    expect(steps()).toHaveTextContent('The game is thinking');
    const stop = screen.getByRole('button', { name: 'Stop' });
    fireEvent.click(stop);
    await act(async () => Promise.resolve());
    fireEvent.click(stop);
    expect(stop).toHaveAttribute('aria-disabled', 'true');
    expect(calls.filter((c) => c === 'stop_game')).toHaveLength(1);
  });
});
