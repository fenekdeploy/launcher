import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { LauncherError, SpaceView } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { SpaceHintBar } from './SpaceHintBar';
import { SpaceHost } from './SpaceHost';
import { SpaceNotice } from './SpaceNotice';
import { diskStopped, openSpace, resetSpace } from './spaceStore';

const GIB = 1024 ** 3;

const full: LauncherError = {
  code: 'DISK_FULL',
  message: 'Full.',
  retryable: true,
  diagnosticId: 'd-1',
  safeDetails: { requiredBytes: 2 * GIB, availableBytes: GIB / 2 },
};

function answer(calls: { cmd: string; args: unknown }[] = []) {
  let free = GIB / 2;
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'space_view') {
      const view: SpaceView = {
        free,
        disk: 'C:',
        spare: { bytes: 3 * GIB, files: 10 },
        disks: [{ mount: 'D:\\', name: 'D:', free: 200 * GIB }],
        bin: null,
        system: true,
      };
      return view;
    }
    if (cmd === 'space_free') return free;
    if (cmd === 'space_sweep') {
      free += 3 * GIB;
      return { bytes: 3 * GIB, files: 10 };
    }
    if (cmd === 'list_backups') return { deletedTotalBytes: 0, deletedBytes: [] };
    if (cmd === 'get_data_place') return { risk: null, leftover: null };
    return null;
  });
  return calls;
}

afterEach(() => {
  resetSpace();
  localStorage.removeItem('ui.spaceHintSnooze');
});

describe('Not enough space', () => {
  it('shows the numbers, clears the launcher’s unused files and goes on with the install', async () => {
    const calls = answer();
    render(
      <>
        <SpaceNotice error={full} instanceId="inst-1" name="Survival" />
        <SpaceHost snapshot={snapshotFixture({ activeOperation: null })} onOpenBackups={() => {}} />
      </>,
    );
    expect(screen.getByText('Not enough disk space.')).toBeVisible();
    expect(screen.getByText(/You need 2\.0 GiB, but only 512.0 MiB is free\./)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Free up space' }));
    expect(await screen.findByRole('dialog', { name: 'Not enough space' })).toBeVisible();
    expect(
      screen.getByText(/“Survival” needs 2\.0 GiB, but disk C: only has 512.0 MiB free\./),
    ).toBeVisible();
    expect(screen.getByText('Disk D: · 200.0 GiB free')).toBeVisible();
    fireEvent.click(await screen.findByRole('button', { name: 'Clear' }));
    await waitFor(
      () => {
        expect(calls.some((c) => c.cmd === 'install_instance')).toBe(true);
      },
      { timeout: 5000 },
    );
    expect(calls.find((c) => c.cmd === 'space_sweep')?.args).toMatchObject({
      request: { payload: { need: 2 * GIB } },
    });
    expect(calls.some((c) => c.cmd === 'space_continued')).toBe(true);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('opens for a mod the disk stopped and adds it again once there is room', async () => {
    const calls = answer();
    const again: { command: string; args: Record<string, unknown> }[] = [];
    render(
      <SpaceHost snapshot={snapshotFixture({ activeOperation: null })} onOpenBackups={() => {}} />,
    );
    const args = { request: { requestId: 'r-1', payload: { projectId: 'p' } } };
    diskStopped('mods_add', args, full, (command, withArgs) => {
      again.push({ command, args: withArgs });
      return Promise.resolve(null);
    });
    expect(await screen.findByRole('dialog', { name: 'Not enough space' })).toBeVisible();
    expect(
      screen.getByText(
        'Once there’s enough space, the launcher finishes what it started by itself.',
      ),
    ).toBeVisible();
    fireEvent.click(await screen.findByRole('button', { name: 'Clear' }));
    await waitFor(
      () => {
        expect(again).toHaveLength(1);
      },
      { timeout: 5000 },
    );
    expect(again[0]?.command).toBe('mods_add');
    expect(again[0]?.args).toMatchObject({ request: { payload: { projectId: 'p' } } });
    expect((again[0]?.args.request as { requestId: string }).requestId).not.toBe('r-1');
    expect(calls.some((c) => c.cmd === 'install_instance')).toBe(false);
  });

  it('leaves installs to their own notice', () => {
    diskStopped('install_instance', { request: { requestId: 'r' } }, full, () =>
      Promise.resolve(null),
    );
    render(
      <SpaceHost snapshot={snapshotFixture({ activeOperation: null })} onOpenBackups={() => {}} />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it.each([
    'worlds_export',
    'save_export',
    'server_pack_export',
    'mods_export_pack',
    'export_diagnostics',
  ])('leaves %s to the error beside its button', (command) => {
    // The full disk is the one the player saves to, not the launcher's.
    diskStopped(command, { request: { requestId: 'r' } }, full, () => Promise.resolve(null));
    render(
      <SpaceHost snapshot={snapshotFixture({ activeOperation: null })} onOpenBackups={() => {}} />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('keeps the install waiting while the window clears room', () => {
    answer();
    openSpace({ need: 2 * GIB, free: GIB / 2, instanceId: 'i-1', name: 'Survival' });
    const clearing = snapshotFixture({
      activeOperation: { kind: 'relocate', instanceId: null, operationId: 'op-1' },
    });
    const { rerender } = render(<SpaceHost snapshot={clearing} onOpenBackups={() => {}} />);
    const promise = 'Once there’s enough space, the install carries on by itself.';
    expect(screen.getByText(promise)).toBeVisible();
    // A game or another install: the promise goes with the wait.
    const other = snapshotFixture({
      activeOperation: { kind: 'launch', instanceId: 'i-2', operationId: 'op-2' },
    });
    rerender(<SpaceHost snapshot={other} onOpenBackups={() => {}} />);
    expect(screen.queryByText(promise)).toBeNull();
  });
});

describe('The home hint on a nearly full disk', () => {
  function hint(free: number, other: boolean) {
    answer();
    mockIPC((cmd) => {
      if (cmd === 'space_hint')
        return {
          free,
          disk: 'C:',
          other: other ? { mount: 'D:\\', name: 'D:', free: 380 * GIB } : null,
        };
      if (cmd === 'space_view')
        return {
          free,
          disk: 'C:',
          spare: { bytes: 0, files: 0 },
          disks: [{ mount: 'D:\\', name: 'D:', free: 380 * GIB }],
          bin: null,
          system: true,
        } satisfies SpaceView;
      if (cmd === 'list_backups') return { deletedTotalBytes: 0, deletedBytes: [] };
      return null;
    });
  }

  it('offers the roomier disk and opens the window with it', async () => {
    hint(4 * GIB, true);
    render(
      <>
        <SpaceHintBar changes={null} />
        <SpaceHost snapshot={snapshotFixture({ activeOperation: null })} onOpenBackups={() => {}} />
      </>,
    );
    expect(
      await screen.findByText(/C:.* is almost full\. .*D:.* has 380\.0 GiB free\./),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /Move to .*D:/ }));
    expect(await screen.findByRole('dialog', { name: 'Not enough space' })).toBeVisible();
    expect(await screen.findByText('Disk D: · 380.0 GiB free')).toBeVisible();
  });

  it('warns alone without a roomier disk, and stays closed once closed', async () => {
    hint(3 * GIB, false);
    const { unmount } = render(<SpaceHintBar changes={null} />);
    expect(await screen.findByText(/C:.* is almost full: 3\.0 GiB free\./)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Free up space' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText(/is almost full/)).toBeNull();
    unmount();
    render(<SpaceHintBar changes="op-2" />);
    await waitFor(() => {
      expect(screen.queryByText(/is almost full/)).toBeNull();
    });
  });
});
