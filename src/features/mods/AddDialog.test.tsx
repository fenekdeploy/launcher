import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, ModsPlan, RunSummary, StopAnswer } from '../../lib/contracts';
import { appStore } from '../../lib/store';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { AddDialog } from './AddDialog';

const instance = instanceFixture({ health: 'ready' });

const run: RunSummary = {
  runId: 'r1',
  kind: 'game',
  instanceId: instance.id,
  state: 'running',
  startedAt: '2026-12-21T12:00:00Z',
  windowOpened: true,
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
};

const plan: ModsPlan = {
  items: [
    {
      projectId: 'p1',
      title: 'Sodium',
      kind: 'mod',
      icon: null,
      versionId: 'v1',
      number: '1.0',
      published: 0,
      fileName: 'sodium.jar',
      size: 10,
      kept: true,
      dependency: false,
      path: 'mods/sodium.jar',
      replaces: null,
      present: false,
    },
  ],
  missing: [],
  conflicts: [],
  misfit: null,
  totalBytes: 10,
  approval: null,
  turnOn: [],
  problems: [],
  instead: null,
};

/** The plan the launcher answers with. */
let planned: ModsPlan = plan;

/** The dialog beside a running game that answers `stop_game` with `answers`, in order. */
async function open(...answers: (StopAnswer | Promise<StopAnswer>)[]) {
  const stops: unknown[] = [];
  const queued: unknown[] = [];
  const cancels: unknown[] = [];
  let snapshot: AppSnapshot = snapshotFixture({
    instances: [instance],
    currentRun: run,
    activeOperation: { operationId: 'o1', kind: 'launch', instanceId: instance.id },
  });
  mockIPC((cmd, args) => {
    if (cmd === 'get_app_snapshot') return snapshot;
    if (cmd === 'mods_plan') return planned;
    if (cmd === 'stop_game') {
      stops.push((args as { request: { payload: { how: string } } }).request.payload.how);
      return answers.shift() ?? 'saving';
    }
    if (cmd === 'cancel_operation') {
      cancels.push((args as { request: { payload: { operationId: string } } }).request.payload);
      return { state: 'cancel_requested' };
    }
    if (cmd === 'mods_enqueue_content') {
      queued.push(args);
      return 'job-1';
    }
    return null;
  });
  render(
    <AddDialog
      target={{
        instance,
        world: null,
        versionId: 'v1',
        title: 'Sodium',
        kind: 'mod',
        replaces: null,
      }}
      onClose={vi.fn()}
    />,
  );
  // An earlier test's queued job may still hold the store and its old snapshot.
  act(() => {
    appStore.refresh();
  });
  const button = await screen.findByRole('button', { name: 'Close game and install' });
  const now = async (change: Partial<AppSnapshot>) => {
    snapshot = { ...snapshot, ...change, revision: snapshot.revision + 1 };
    await act(async () => {
      appStore.refresh();
      await Promise.resolve();
    });
  };
  return { stops, queued, cancels, button, now };
}

describe('AddDialog beside a running game', () => {
  afterEach(() => {
    vi.useRealTimers();
    planned = plan;
  });

  it('closes the game with a save and installs once it let go of the files', async () => {
    const { stops, queued, button, now } = await open('saving');
    fireEvent.click(button);
    expect(await screen.findByRole('button', { name: 'Closing the game…' })).toBeVisible();
    expect(stops).toEqual(['save']);
    // The run is over, but its files are still held.
    await now({ currentRun: null });
    expect(queued).toHaveLength(0);
    await now({ activeOperation: null });
    await waitFor(() => {
      expect(queued).toHaveLength(1);
    });
  });

  it('asks before a stop that loses what is not saved', async () => {
    const { stops, queued, button } = await open('ask', 'stopped');
    fireEvent.click(button);
    const stop = await screen.findByRole('button', { name: 'Stop without saving' });
    expect(queued).toHaveLength(0);
    expect(stops).toEqual(['save']);
    fireEvent.click(stop);
    await waitFor(() => {
      expect(stops).toEqual(['save', 'now']);
    });
  });

  it('offers to stop a game that does not close in time', async () => {
    const { stops, queued, button, now } = await open('saving');
    fireEvent.click(button);
    await screen.findByRole('button', { name: 'Closing the game…' });
    // The launcher says the game has been quiet too long, as it does everywhere.
    await now({ currentRun: { ...run, state: 'stopping', stopOverdue: true } });
    expect(screen.getByRole('button', { name: 'Stop without saving' })).toBeVisible();
    expect(queued).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Keep waiting' }));
    await waitFor(() => {
      expect(stops).toEqual(['save', 'wait']);
    });
    await now({ currentRun: { ...run, state: 'stopping', stopOverdue: false } });
    expect(screen.getByRole('button', { name: 'Closing the game…' })).toBeVisible();
  });

  it('closes a next run with a save again', async () => {
    const { stops, button, now } = await open('ask', 'saving');
    fireEvent.click(button);
    await screen.findByRole('button', { name: 'Stop without saving' });
    await now({ currentRun: { ...run, runId: 'r2' } });
    expect(screen.queryByRole('button', { name: 'Stop without saving' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Close game and install' }));
    await waitFor(() => {
      expect(stops).toEqual(['save', 'save']);
    });
  });

  it('drops a late answer to an earlier try', async () => {
    let late: (answer: StopAnswer) => void = () => undefined;
    const first = new Promise<StopAnswer>((resolve) => {
      late = resolve;
    });
    const { stops, button, now } = await open(first, 'stopped');
    fireEvent.click(button);
    await now({ currentRun: { ...run, state: 'stopping', stopOverdue: true } });
    fireEvent.click(screen.getByRole('button', { name: 'Stop without saving' }));
    await act(async () => {
      late('ask');
      await Promise.resolve();
    });
    expect(stops).toEqual(['save', 'now']);
    expect(screen.getByRole('button', { name: 'Closing the game…' })).toBeVisible();
  });

  it('calls off a game that is still starting, and closes it if its window came up', async () => {
    const { stops, cancels, queued, button, now } = await open('none', 'saving');
    await now({ currentRun: { ...run, state: 'spawning' } });
    fireEvent.click(button);
    await waitFor(() => {
      expect(cancels).toEqual([{ operationId: 'o1' }]);
    });
    expect(stops).toEqual(['save']);
    expect(screen.getByRole('button', { name: 'Closing the game…' })).toBeVisible();
    // Called off too late: the game has its window, so it closes with a save.
    await now({ currentRun: { ...run, state: 'running' } });
    await waitFor(() => {
      expect(stops).toEqual(['save', 'save']);
    });
    await now({ currentRun: null, activeOperation: null });
    await waitFor(() => {
      expect(queued).toHaveLength(1);
    });
  });

  it('offers no other version while the game closes', async () => {
    planned = { ...plan, instead: { versionId: 'v2', number: '2.0' } };
    const { button } = await open('saving');
    expect(screen.getByRole('button', { name: /2\.0/ })).toBeVisible();
    fireEvent.click(button);
    await screen.findByRole('button', { name: 'Closing the game…' });
    expect(screen.queryByRole('button', { name: /2\.0/ })).toBeNull();
  });
});
