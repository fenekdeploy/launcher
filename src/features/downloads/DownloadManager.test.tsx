import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { OperationProgress, OperationResult } from '../../lib/contracts';
import { instanceFixture, snapshotFixture, yesterdayNoon } from '../../test/fixtures';
import { putAside } from '../network/approvalStore';
import { MeteredApproval } from '../network/MeteredApproval';
import { DownloadManager } from './DownloadManager';

const a = instanceFixture({ displayName: 'Survival' });
const b = instanceFixture({
  id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
  displayName: 'Modded',
  loader: { kind: 'fabric', version: '0.16.14' },
});

const progress: OperationProgress = {
  sessionEpoch: 'epoch-1',
  operationId: 'op-1',
  instanceId: a.id,
  kind: 'install',
  sequence: 3,
  revision: 1,
  phase: 'downloading',
  downloadedBytes: 256 * 1024 * 1024,
  totalDownloadBytes: 1024 * 1024 * 1024,
  verifiedFiles: 1200,
  totalFiles: 4000,
  bytesPerSecond: 8 * 1024 * 1024,
  currentFiles: ['client.jar', 'lwjgl-3.3.3.jar'],
  approval: null,
  timestamp: '2026-10-17T00:00:00Z',
};

afterEach(() => {
  vi.useRealTimers();
});

/** The panel's text with the spaces a screen shows (the file name is a span of its own). */
function text(element: HTMLElement) {
  return element.textContent.replace(/\s+/g, ' ').trim();
}

const done: OperationResult = {
  operationId: 'op-0',
  instanceId: b.id,
  kind: 'install',
  outcome: 'succeeded',
  error: null,
  finishedAt: new Date(yesterdayNoon()).toISOString(),
  downloadedFiles: 3120,
  networkBytes: 480_000_000,
  reusedFiles: 0,
};

describe('DownloadManager', () => {
  it('shows the running download, its files and the queue', async () => {
    vi.useFakeTimers();
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'cancel_operation') return { state: 'removed' };
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    render(
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a, b],
          activeOperation: { kind: 'install', instanceId: a.id, operationId: 'op-1' },
          operationProgress: progress,
          queue: [
            { queueId: 'q-1', instanceId: b.id, kind: 'repair', queuedAt: '2026-10-17T00:00:00Z' },
          ],
        })}
      />,
    );
    // The row says how far it got, and how many wait; its name stays the same.
    const button = screen.getByRole('button', { name: 'Downloads' });
    expect(button).toHaveTextContent('Downloads 25%');
    expect(button).toHaveAttribute('data-working', 'true');
    expect(button).toHaveTextContent('1');
    fireEvent.click(button);
    const panel = screen.getByRole('region', { name: 'Downloads' });
    expect(screen.getByRole('heading', { name: 'Downloads' })).toHaveFocus();
    expect(screen.getByText('Survival')).toBeVisible();
    expect(screen.getByText('Installation: downloading, 25%')).toBeVisible();
    expect(screen.getByRole('progressbar', { name: 'Download progress' })).toHaveAttribute(
      'value',
      '25',
    );
    expect(text(panel)).toContain(
      '256.0 MiB of 1.0 GiB, 8.0 MiB/s. 1,200 of 4,000 files. Downloading client.jar',
    );
    expect(screen.getByText('client.jar')).toHaveAttribute('dir', 'ltr');
    act(() => {
      vi.advanceTimersByTime(1300);
    });
    expect(screen.getByText('lwjgl-3.3.3.jar')).toBeVisible();
    expect(screen.getByRole('heading', { name: 'In queue: 1' })).toBeVisible();
    expect(screen.getByText('Modded')).toBeVisible();
    expect(screen.getByText('Repair. Starts when the current task is done.')).toBeVisible();
    vi.useRealTimers();
    fireEvent.click(screen.getByRole('button', { name: 'Remove “Modded” from the queue' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'cancel_operation')?.args).toMatchObject({
        request: { payload: { operationId: 'q-1' } },
      });
    });
  });

  it('cancels the running operation, once', async () => {
    const calls: string[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'cancel_operation') {
        const { request } = args as { request: { payload: { operationId: string } } };
        calls.push(request.payload.operationId);
        return { state: 'cancel_requested' };
      }
      return null;
    });
    const view = (phase: OperationProgress['phase']) => (
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a],
          activeOperation: { kind: 'install', instanceId: a.id, operationId: 'op-1' },
          operationProgress: { ...progress, phase },
        })}
      />
    );
    const { rerender } = render(view('downloading'));
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls).toEqual(['op-1']);
    });
    rerender(view('cancel_requested'));
    const cancelling = screen.getByRole('button', { name: 'Cancelling…' });
    expect(cancelling).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(cancelling);
    expect(calls).toEqual(['op-1']);
  });

  it('shows a world going to the cloud, on the rail too', async () => {
    mockIPC((cmd) =>
      cmd === 'sync_state'
        ? {
            transfer: {
              way: 'up',
              cloud: 'google',
              name: 'Island',
              bytes: 128 * 1024 * 1024,
              total: 512 * 1024 * 1024,
            },
          }
        : null,
    );
    render(<DownloadManager snapshot={snapshotFixture({ instances: [a] })} />);
    const rail = screen.getByRole('button', { name: 'Downloads' });
    await waitFor(() => {
      expect(rail).toHaveTextContent('25%');
    });
    fireEvent.click(rail);
    expect(screen.getByText('Sending worlds to Google Drive')).toBeVisible();
    expect(screen.getByText(/128\.0 MiB of 512\.0 MiB/)).toBeVisible();
    expect(screen.queryByText('Nothing is downloading.')).toBeNull();
  });

  it('says downloads are quieter while the game runs, and goes faster once', async () => {
    let calls = 0;
    mockIPC((cmd) => {
      if (cmd === 'faster_downloads') {
        calls += 1;
        return true;
      }
      return null;
    });
    const view = (slowed: boolean) => (
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a],
          activeOperation: { kind: 'install', instanceId: a.id, operationId: 'op-1' },
          operationProgress: progress,
          quiet: { slowed },
        })}
      />
    );
    const { rerender } = render(view(true));
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    expect(screen.getByRole('status')).toHaveTextContent('Slower while playing');
    const faster = screen.getByRole('button', { name: 'Faster' });
    expect(faster).toHaveAttribute(
      'title',
      'Download at full speed until the current downloads finish',
    );
    fireEvent.click(faster);
    await waitFor(() => {
      expect(calls).toBe(1);
    });
    rerender(view(false));
    expect(screen.queryByText('Slower while playing')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Faster' })).toBeNull();
  });

  it('keeps a file name readable between progress updates', () => {
    vi.useFakeTimers();
    mockIPC(() => null);
    const view = (currentFiles: string[]) => (
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a],
          activeOperation: { kind: 'install', instanceId: a.id, operationId: 'op-1' },
          operationProgress: { ...progress, currentFiles },
        })}
      />
    );
    const { rerender } = render(view(['a.ogg', 'b.ogg']));
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    expect(screen.getByText('a.ogg')).toBeVisible();
    rerender(view(['b.ogg', 'a.ogg', 'c.ogg']));
    expect(screen.getByText('a.ogg')).toBeVisible();
    act(() => {
      vi.advanceTimersByTime(1300);
    });
    expect(screen.getByText('c.ogg')).toBeVisible();
    rerender(view([]));
    expect(screen.queryByText(/\.ogg/)).toBeNull();
  });

  it('marks a download that waits for permission, and shows its question again', () => {
    mockIPC((cmd) => (cmd === 'get_app_snapshot' ? snapshotFixture() : null));
    const snapshot = snapshotFixture({
      instances: [a],
      activeOperation: { kind: 'install', instanceId: a.id, operationId: 'op-asks' },
      operationProgress: {
        ...progress,
        operationId: 'op-asks',
        phase: 'awaiting_approval',
        downloadedBytes: 0,
        currentFiles: [],
        approval: {
          bytes: 550 * 1024 * 1024,
          files: 3955,
          reason: 'large',
          monthBytes: 0,
          monthlyLimitMib: 0,
        },
      },
    });
    render(
      <>
        <DownloadManager snapshot={snapshot} />
        <MeteredApproval snapshot={snapshot} />
      </>,
    );
    const button = screen.getByRole('button', { name: 'Downloads' });
    expect(button).toHaveAttribute('data-asking', 'true');
    // The question is a dialog of its own: the panel stays closed. Put aside, it can be
    // shown again from the panel.
    expect(screen.getByRole('dialog', { name: 'Download 550.0 MiB?' })).toBeVisible();
    expect(screen.queryByRole('region', { name: 'Downloads' })).toBeNull();
    act(() => {
      putAside('op-asks');
    });
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(button);
    expect(screen.getByRole('region', { name: 'Downloads' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Show prompt' }));
    expect(screen.getByRole('dialog', { name: 'Download 550.0 MiB?' })).toBeVisible();
  });

  it('counts checked files before anything downloads', () => {
    mockIPC(() => null);
    render(
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a],
          activeOperation: { kind: 'repair', instanceId: a.id, operationId: 'op-1' },
          operationProgress: {
            ...progress,
            kind: 'repair',
            phase: 'checking_files',
            downloadedBytes: 0,
            totalDownloadBytes: 0,
            verifiedFiles: 1000,
            bytesPerSecond: null,
            currentFiles: [],
          },
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    expect(screen.getByText('Repair: checking files, 25%')).toBeVisible();
    // Only the sentences that are known.
    expect(screen.getByText('1,000 of 4,000 files.')).toBeVisible();
  });

  it('says how recent operations ended', () => {
    mockIPC(() => null);
    render(
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a, b],
          recentOperations: [
            done,
            {
              ...done,
              operationId: 'op-f',
              instanceId: null,
              kind: 'repair',
              outcome: 'cancelled',
              finishedAt: new Date().toISOString(),
              downloadedFiles: 0,
            },
          ],
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    const recent = screen.getByRole('list', { name: '' });
    expect(text(recent)).toContain(
      'ModdedSucceededInstallation finished yesterday. Downloaded 457.8 MiB, 3,120 files.',
    );
    // A removed installation keeps its row, without a tile.
    expect(text(recent)).toContain('Removed installationCancelledRepair cancelled today.');
  });

  it('names the version of installations that share a name', () => {
    mockIPC(() => null);
    const twin = instanceFixture({
      id: '2f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Survival',
      versionId: '1.20.1',
    });
    render(
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a, twin],
          queue: [{ queueId: 'q-1', instanceId: twin.id, kind: 'install', queuedAt: '' }],
          network: 'offline',
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    expect(screen.getByText('Minecraft 1.20.1')).toBeVisible();
    expect(screen.getByText('Installation. Waiting for an internet connection.')).toBeVisible();
    // Its Remove names the version too.
    expect(
      screen.getByRole('button', { name: 'Remove “Survival Minecraft 1.20.1” from the queue' }),
    ).toBeVisible();
  });

  it('shows the month on a metered connection', async () => {
    mockIPC((cmd) =>
      cmd === 'get_traffic'
        ? {
            month: '2026-10',
            thisMonth: { game: 1024 ** 3, java: 0, loaders: 0, metadata: 0, mods: 0 },
            earlier: [],
          }
        : null,
    );
    const base = snapshotFixture();
    const { rerender } = render(
      <DownloadManager
        snapshot={{ ...base, settings: { ...base.settings, metered: true, monthlyLimitMib: 5120 } }}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    expect(
      await screen.findByText('Metered connection: 1.0 GiB of 5.0 GiB downloaded this month.'),
    ).toBeVisible();
    rerender(
      <DownloadManager
        snapshot={{ ...base, settings: { ...base.settings, metered: true, monthlyLimitMib: 0 } }}
      />,
    );
    expect(screen.getByText('Metered connection: 1.0 GiB downloaded this month.')).toBeVisible();
    rerender(<DownloadManager snapshot={base} />);
    expect(screen.queryByText(/Metered connection/)).toBeNull();
  });

  it('is idle without downloads, and closes back to its row', () => {
    mockIPC(() => null);
    render(<DownloadManager snapshot={snapshotFixture()} />);
    const button = screen.getByRole('button', { name: 'Downloads' });
    expect(button).not.toHaveAttribute('data-working');
    fireEvent.click(button);
    expect(screen.getByText('Nothing is downloading.')).toBeVisible();
    fireEvent.keyDown(screen.getByRole('heading', { name: 'Downloads' }), { key: 'Escape' });
    expect(screen.queryByText('Nothing is downloading.')).toBeNull();
    expect(button).toHaveFocus();
    fireEvent.click(button);
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('region', { name: 'Downloads' })).toBeNull();
    expect(button).toHaveFocus();
  });

  it('opens as a sheet on a phone, which the dimmed page and Back close', () => {
    mockIPC(() => null);
    const agent = vi.spyOn(window.navigator, 'userAgent', 'get');
    agent.mockReturnValue('Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36');
    // A step back comes back as a popstate, as in a browser.
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    try {
      const sheet = vi.fn();
      render(<DownloadManager snapshot={snapshotFixture()} onSheet={sheet} />);
      fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
      // Over the page, out of the drawer the row sits in, which closes for it.
      const panel = screen.getByRole('region', { name: 'Downloads' });
      expect(panel.parentElement?.parentElement).toBe(document.body);
      expect(sheet).toHaveBeenCalledOnce();
      fireEvent.click(panel.previousElementSibling as Element);
      expect(screen.queryByRole('region', { name: 'Downloads' })).toBeNull();
      fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
      expect(screen.getByRole('region', { name: 'Downloads' })).toBeVisible();
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      expect(screen.queryByRole('region', { name: 'Downloads' })).toBeNull();
    } finally {
      steps.mockRestore();
      agent.mockRestore();
    }
  });

  it('shows packs preparing in the catalog and lets the player cancel them', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_cancel_preparing_pack') return true;
      return null;
    });
    render(
      <DownloadManager
        snapshot={snapshotFixture({
          preparingPacks: [
            {
              id: 'prep-1',
              version: 'ver-pack-1',
              title: 'Prominence II',
              displayName: 'Prominence II',
              state: 'preparing',
              kept: 12,
              total: 40,
              error: null,
            },
          ],
        })}
      />,
    );
    const button = screen.getByRole('button', { name: 'Downloads' });
    expect(button).toHaveAttribute('data-working', 'true');
    expect(button).toHaveTextContent('1');
    fireEvent.click(button);
    expect(screen.getByText('Prominence II')).toBeVisible();
    expect(screen.getByText('The catalog is preparing the modpack: 12 of 40')).toBeVisible();
    expect(screen.getByRole('progressbar', { name: 'Download progress' })).toHaveAttribute(
      'value',
      '12',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mods_cancel_preparing_pack')?.args).toMatchObject({
        request: { payload: { id: 'prep-1' } },
      });
    });
  });

  it('shows pack summary notes and offers retry without copy on a world copy failure', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_retry_pack_without_copy') {
        return { operationId: 'op-retry', queued: false };
      }
      return null;
    });
    render(
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a, b],
          recentOperations: [
            {
              ...done,
              operationId: 'op-pack-ok',
              instanceId: a.id,
              pack: { updated: true, keptYours: 2, leftOut: 1, removedByYou: 0, pinned: 1 },
            },
            {
              ...done,
              operationId: 'op-pack-copy-fail',
              instanceId: b.id,
              outcome: 'failed',
              downloadedFiles: 0,
              networkBytes: 0,
              error: {
                code: 'DISK_FULL',
                message: 'Could not copy world',
                retryable: false,
                diagnosticId: 'diag-copy',
                safeDetails: { step: 'worldCopy' },
                operationId: 'op-pack-copy-fail',
              },
            },
          ],
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    const recent = screen.getByRole('list', { name: '' });
    expect(text(recent)).not.toContain('2 files you changed');
    fireEvent.click(within(recent).getByRole('button', { name: /Succeeded/ }));
    expect(text(document.body)).toContain('2 files you changed were left as is.');
    expect(text(document.body)).toContain(
      '1 file was skipped: they aren’t for the game, or they’re somewhere the modpack isn’t allowed to write to.',
    );
    expect(text(document.body)).toContain('1 pinned file was not changed.');
    fireEvent.click(screen.getByRole('button', { name: 'Try again without a copy' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mods_retry_pack_without_copy')?.args).toMatchObject({
        request: { payload: { instanceId: b.id } },
      });
    });
  });

  it('takes out what a folder put in from its finished row, once', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mods_fav_undo') return 2;
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const job = {
      id: 'job-fav',
      instanceId: b.id,
      kind: 'fav_install' as const,
      title: 'Speed',
      state: 'done' as const,
      phase: null,
      bytes: 0,
      totalBytes: 0,
      done: 2,
      total: 3,
      failed: 1,
      world: null,
      error: null,
      paths: ['mods/sodium.jar', 'mods/lithium.jar'],
      undone: null,
    };
    const { rerender } = render(
      <DownloadManager snapshot={snapshotFixture({ instances: [a, b], contentJobs: [job] })} />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Downloads' }));
    expect(
      screen.getByText('2 projects installed. 1 project couldn’t be installed.'),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Undo install' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'mods_fav_undo')).toHaveLength(1);
    });
    expect(calls.find((c) => c.cmd === 'mods_fav_undo')?.args).toMatchObject({
      request: { payload: { id: 'job-fav', withoutCopy: false } },
    });
    // The core says how many came out: the row says so and offers nothing more.
    rerender(
      <DownloadManager
        snapshot={snapshotFixture({
          instances: [a, b],
          contentJobs: [{ ...job, paths: [], undone: 2 }],
        })}
      />,
    );
    expect(screen.getByText('2 files removed.')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Undo install' })).toBeNull();
  });
});
