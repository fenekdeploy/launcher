import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, LauncherError } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { RosettaDialog } from './RosettaDialog';
import { isRosettaRequired, openRosettaGuide, resetRosettaStore } from './rosettaStore';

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

  it('opens automatically on a Rosetta-blocked install, installs Rosetta 2 and goes on with the install', async () => {
    const installRosetta = vi.spyOn(ipc, 'installRosetta').mockResolvedValue(undefined);
    const installInstance = vi.spyOn(ipc, 'installInstance').mockResolvedValue({
      operationId: 'op-2',
    });
    render(<RosettaDialog snapshot={snapshotWithFailedInstall()} />);

    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(screen.getByText(/Minecraft 1\.12\.2 was made for Intel Macs/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    expect(installRosetta).toHaveBeenCalledTimes(1);
    await waitFor(() => {
      expect(installInstance).toHaveBeenCalledWith('inst-1-12-2', expect.any(String));
    });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('says the password window was closed and offers to try again', async () => {
    const closed: LauncherError = {
      code: 'OPERATION_CANCELLED',
      message: 'The Rosetta 2 install was cancelled.',
      retryable: true,
      diagnosticId: 'd',
      safeDetails: { reason: 'rosetta_cancelled' },
    };
    const installRosetta = vi
      .spyOn(ipc, 'installRosetta')
      .mockRejectedValueOnce(closed)
      .mockRejectedValueOnce({ ...closed, code: 'UNSUPPORTED_PLATFORM', safeDetails: {} });
    const installInstance = vi.spyOn(ipc, 'installInstance');
    render(<RosettaDialog snapshot={snapshotWithFailedInstall()} />);

    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    expect(await screen.findByText(/password window was closed/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText(/couldn’t be installed/)).toBeInTheDocument();
    expect(installRosetta).toHaveBeenCalledTimes(2);
    expect(installInstance).not.toHaveBeenCalled();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('starts the game after installing when triggered by a failed launch and stays closed once dismissed until reopened', async () => {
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
    fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    rerender(<RosettaDialog snapshot={{ ...snapshot }} />);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    act(() => {
      openRosettaGuide('run-rosetta-1');
    });
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toBeInTheDocument();
    });

    vi.spyOn(ipc, 'installRosetta').mockResolvedValue(undefined);
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(launchGame).toHaveBeenCalledWith('inst-1-16-5', expect.any(String));
    });
  });

  it('keeps a dismissal in storage, so a remade window does not show it again', () => {
    render(<RosettaDialog snapshot={snapshotWithFailedInstall()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(JSON.parse(localStorage.getItem('rosetta.dismissed') ?? '[]')).toEqual(['op-rosetta-1']);
  });

  it('does not open for an install failure once a game started after it', () => {
    const failed = snapshotWithFailedInstall();
    const played = snapshotWithFailedLaunch();
    const lastRun = played.lastRun && {
      ...played.lastRun,
      state: 'exited' as const,
      error: null,
      startedAt: '2026-12-03T18:30:00Z',
    };
    render(<RosettaDialog snapshot={{ ...failed, lastRun }} />);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('stays hidden when there is no Rosetta 2 error', () => {
    render(<RosettaDialog snapshot={snapshotFixture()} />);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});
