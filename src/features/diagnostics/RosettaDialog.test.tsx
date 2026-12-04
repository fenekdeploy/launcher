import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, LauncherError } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { RosettaDialog } from './RosettaDialog';
import {
  isRosettaRequired,
  openRosettaGuide,
  resetRosettaStore,
  ROSETTA_COMMAND,
} from './rosettaStore';

const ROSETTA_ERROR: LauncherError = {
  code: 'UNSUPPORTED_PLATFORM',
  message:
    'This Minecraft version needs Rosetta 2 on Apple silicon. Open Terminal and run: softwareupdate --install-rosetta, then try again.',
  retryable: false,
  diagnosticId: 'diag-rosetta-1',
  safeDetails: { reason: 'rosetta_required' },
};

function snapshotWithFailedInstall(operationId = 'op-rosetta-1'): AppSnapshot {
  const instance = instanceFixture({
    id: 'inst-1-12-2',
    displayName: 'Classic 1.12.2',
    versionId: '1.12.2',
    health: 'not_installed',
  });
  return snapshotFixture({
    instances: [instance],
    recentOperations: [
      {
        operationId,
        kind: 'install',
        instanceId: instance.id,
        outcome: 'failed',
        finishedAt: '2026-12-03T18:00:00Z',
        downloadedFiles: 0,
        reusedFiles: 0,
        networkBytes: 0,
        error: ROSETTA_ERROR,
      },
    ],
  });
}

function snapshotWithFailedLaunch(runId = 'run-rosetta-1'): AppSnapshot {
  const instance = instanceFixture({
    id: 'inst-1-16-5',
    displayName: 'Fabric 1.16.5',
    versionId: '1.16.5',
    health: 'ready',
  });
  return snapshotFixture({
    instances: [instance],
    lastRun: {
      runId,
      kind: 'game',
      instanceId: instance.id,
      state: 'failed',
      startedAt: '2026-12-03T18:05:00Z',
      endedAt: '2026-12-03T18:05:01Z',
      exitCode: null,
      signal: null,
      durationMs: null,
      error: ROSETTA_ERROR,
      diagnosis: null,
      outputTail: [],
      outputLinesDropped: 0,
      loggingDegraded: false,
      drainTimedOut: false,
      server: null,
    },
  });
}

describe('RosettaDialog', () => {
  beforeEach(() => {
    resetRosettaStore();
    vi.restoreAllMocks();
  });

  it('matches only UNSUPPORTED_PLATFORM errors with rosetta_required reason', () => {
    expect(isRosettaRequired(ROSETTA_ERROR)).toBe(true);
    expect(isRosettaRequired({ ...ROSETTA_ERROR, safeDetails: { reason: 'other' } })).toBe(false);
    expect(isRosettaRequired({ ...ROSETTA_ERROR, code: 'INTERNAL' })).toBe(false);
    expect(isRosettaRequired(null)).toBe(false);
  });

  it('opens automatically on a Rosetta-blocked install and lets the user copy, open Terminal, and retry', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const openTerminal = vi.spyOn(ipc, 'openMacosTerminal').mockResolvedValue(undefined);
    const installInstance = vi.spyOn(ipc, 'installInstance').mockResolvedValue({
      operationId: 'op-rosetta-2',
    });

    render(<RosettaDialog snapshot={snapshotWithFailedInstall()} />);

    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByText(/1\.12\.2/)).toBeInTheDocument();
    expect(screen.getByText(ROSETTA_COMMAND)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith(ROSETTA_COMMAND);
      expect(screen.getByRole('button', { name: 'Copied' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Open Terminal' }));
    expect(openTerminal).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(installInstance).toHaveBeenCalledWith('inst-1-12-2', expect.any(String));
    });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('retries launchGame when triggered by a failed launch and stays closed once dismissed until reopened', async () => {
    const launchGame = vi.spyOn(ipc, 'launchGame').mockResolvedValue({
      runId: 'run-rosetta-2',
      kind: 'game',
      instanceId: 'inst-1-16-5',
      state: 'preflight',
      startedAt: '2026-12-03T18:06:00Z',
      endedAt: null,
      exitCode: null,
      signal: null,
      durationMs: null,
      error: null,
      diagnosis: null,
      outputTail: [],
      outputLinesDropped: 0,
      loggingDegraded: false,
      drainTimedOut: false,
      server: null,
    });
    const snapshot = snapshotWithFailedLaunch();
    const { rerender } = render(<RosettaDialog snapshot={snapshot} />);

    expect(screen.getByRole('dialog')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    rerender(<RosettaDialog snapshot={{ ...snapshot }} />);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    act(() => {
      openRosettaGuide('run-rosetta-1');
    });
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(launchGame).toHaveBeenCalledWith('inst-1-16-5', expect.any(String));
    });
  });

  it('stays hidden when there is no Rosetta 2 error', () => {
    render(<RosettaDialog snapshot={snapshotFixture()} />);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});
