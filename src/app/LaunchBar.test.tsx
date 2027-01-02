import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, InstanceSummary, OperationResult } from '../lib/contracts';
import { accountFixture, instanceFixture, snapshotFixture } from '../test/fixtures';
import { iconPaths } from '../test/icons';
import { forgetUnsaved, useUnsaved } from '../lib/unsaved';
import { LaunchBar } from './LaunchBar';
import { LeaveDialog } from './LeaveDialog';

let launchFails = false;
/** Launch asks that wait for an answer, until set back. */
let launchWaits = false;

function backend() {
  launchFails = false;
  launchWaits = false;
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'install_instance' || cmd === 'repair_instance') return { operationId: 'op-1' };
    if (cmd === 'launch_game') {
      if (launchWaits) return new Promise(() => undefined);
      if (launchFails) {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
        throw {
          code: 'AUTH_NOT_CONFIGURED',
          message: 'Sign-in is not configured in this build.',
          retryable: false,
          diagnosticId: 'd',
        };
      }
      return { runId: 'run-1', kind: 'game', state: 'preflight' };
    }
    if (cmd === 'set_instance_profile') return instanceFixture();
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  return calls;
}

/** A snapshot with these installations, the first one chosen. */
function chosen(instances: InstanceSummary[], rest: Partial<AppSnapshot> = {}): AppSnapshot {
  return snapshotFixture({
    instances,
    settings: { ...snapshotFixture().settings, selectedInstanceId: instances[0]?.id ?? null },
    ...rest,
  });
}

const QUEUED = {
  queueId: 'q-1',
  instanceId: instanceFixture().id,
  kind: 'install' as const,
  queuedAt: '2026-10-17T00:00:00Z',
};

function cancelledInstall(): OperationResult {
  return {
    operationId: 'op-0',
    instanceId: instanceFixture().id,
    kind: 'install',
    outcome: 'cancelled',
    error: null,
    finishedAt: '2026-10-17T00:00:00Z',
    downloadedFiles: 10,
    networkBytes: 1000,
    reusedFiles: 0,
  };
}

function bar() {
  return screen.getByRole('region', { name: 'Launch' });
}

describe('LaunchBar', () => {
  it('asks once about a connected gamepad before Play, then plays', async () => {
    const calls = backend();
    window.localStorage.removeItem('gamepad.asked');
    Object.defineProperty(navigator, 'getGamepads', {
      configurable: true,
      value: () => [{ id: 'Xbox Wireless Controller', connected: true }],
    });
    try {
      const instance = instanceFixture({ health: 'ready' });
      const { rerender } = render(
        <LaunchBar snapshot={chosen([instance])} onOpenInstallations={vi.fn()} />,
      );
      fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
      const ask = within(bar()).getByRole('group', { name: 'Gamepad' });
      expect(ask).toHaveTextContent('A gamepad is connected. Turn on gamepad controls?');
      expect(calls.some((c) => c.cmd === 'launch_game')).toBe(false);
      fireEvent.click(within(ask).getByRole('button', { name: 'Play without it' }));
      await waitFor(() => {
        expect(calls.some((c) => c.cmd === 'launch_game')).toBe(true);
      });
      // Asked once for this installation.
      rerender(<LaunchBar snapshot={chosen([{ ...instance }])} onOpenInstallations={vi.fn()} />);
      fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
      expect(within(bar()).queryByRole('group', { name: 'Gamepad' })).toBeNull();
    } finally {
      Reflect.deleteProperty(navigator, 'getGamepads');
    }
  });

  it('leads to the crash search when its mods could not be put back', async () => {
    mockIPC((cmd) => {
      if (cmd === 'launch_game') {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
        throw {
          code: 'INSTANCE_BUSY',
          message:
            'The launcher couldn’t turn some mods back on after the search for the culprit. Close any program that’s using the mods folder and try again.',
          retryable: true,
          diagnosticId: 'd',
          safeDetails: { crashSearch: 'held' },
        };
      }
      return null;
    });
    const open = vi.fn();
    render(
      <LaunchBar
        snapshot={chosen([instanceFixture({ health: 'ready' })])}
        onOpenInstallations={open}
      />,
    );
    fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
    expect(await within(bar()).findByRole('alert')).toHaveTextContent(
      'couldn’t turn some mods back on',
    );
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('starts without the sandbox only when the player presses it', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'launch_game') {
        if (!calls.some((c) => c.cmd === 'update_instance_settings')) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw {
            code: 'REPAIR_REQUIRED',
            message: 'The sandbox couldn’t prepare this installation’s files.',
            retryable: false,
            diagnosticId: 'd',
            safeDetails: { sandbox: 'failed' },
          };
        }
        return { runId: 'run-1', kind: 'game', state: 'preflight' };
      }
      if (cmd === 'update_instance_settings') return instanceFixture();
      return null;
    });
    const instance = instanceFixture({
      health: 'ready',
      sandbox: { on: true, offline: false, support: 'full' },
    });
    render(<LaunchBar snapshot={chosen([instance])} onOpenInstallations={vi.fn()} />);
    const starts = () => calls.filter((c) => c.cmd === 'launch_game').length;
    fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
    await within(bar()).findByRole('button', { name: 'Launch without sandbox' });
    expect(within(bar()).getByRole('alert')).toBeVisible();
    // Another try keeps the sandbox on.
    fireEvent.click(within(bar()).getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(starts()).toBe(2);
    });
    expect(calls.some((c) => c.cmd === 'update_instance_settings')).toBe(false);
    fireEvent.click(await within(bar()).findByRole('button', { name: 'Launch without sandbox' }));
    // The settings are being saved: another try waits with it.
    fireEvent.click(within(bar()).getByRole('button', { name: 'Try again' }));
    expect(starts()).toBe(2);
    await waitFor(() => {
      expect(starts()).toBe(3);
    });
    expect(calls.find((c) => c.cmd === 'update_instance_settings')?.args).toMatchObject({
      request: { payload: { instanceId: instance.id, sandbox: false } },
    });
  });

  it('asks about settings not saved before Play and starts once they are saved', async () => {
    const calls = backend();
    const instance = instanceFixture({ health: 'ready' });
    const save = vi.fn(() => Promise.resolve(true));
    function Editing() {
      useUnsaved(true, { save, discard: vi.fn() });
      return null;
    }
    render(
      <>
        <Editing />
        <LeaveDialog />
        <LaunchBar snapshot={chosen([instance])} onOpenInstallations={vi.fn()} />
      </>,
    );
    fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
    const ask = await screen.findByRole('dialog');
    expect(calls.some((c) => c.cmd === 'launch_game')).toBe(false);
    fireEvent.click(within(ask).getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'launch_game')).toBe(true);
    });
    expect(save).toHaveBeenCalledTimes(1);
    forgetUnsaved();
  });

  it('plays as the default player or the chosen one, always labelled Play', async () => {
    const calls = backend();
    const instance = instanceFixture({ health: 'ready' });
    const { rerender } = render(
      <LaunchBar snapshot={chosen([instance])} onOpenInstallations={vi.fn()} />,
    );
    expect(within(bar()).getByText('Survival')).toBeVisible();
    // The default is starred: its words are the tooltip and each option's name.
    const playAs = () => within(bar()).getByRole('combobox', { name: 'Play as' });
    expect(playAs()).toHaveTextContent('Tester');
    expect(playAs()).toHaveAttribute('title', 'Default: Tester');
    fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'launch_game')?.args).toMatchObject({
        request: { payload: { instanceId: instance.id } },
      });
    });

    const account = accountFixture({
      accounts: [
        { profileId: 'steve', profileName: 'Steve_Test', state: 'verified_access', error: null },
      ],
      notokenProfiles: [{ id: 'alex', name: 'Alex' }],
      defaultProfile: { kind: 'microsoft', id: 'steve' },
    });
    rerender(
      <LaunchBar snapshot={chosen([instance], { account })} onOpenInstallations={vi.fn()} />,
    );
    launchFails = true;
    fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
    expect(await within(bar()).findByRole('alert')).toHaveTextContent(
      'Sign-in is not configured in this build.',
    );
    fireEvent.click(playAs());
    const options = screen.getAllByRole('option').map((o) => o.getAttribute('aria-label'));
    expect(options).toEqual(['Default: Steve_Test (Microsoft)', 'Alex']);
    expect(screen.getByRole('option', { name: /^Default/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    fireEvent.click(screen.getByRole('option', { name: 'Alex' }));
    expect(screen.queryByRole('listbox')).toBeNull();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_instance_profile')?.args).toMatchObject({
        request: {
          payload: { instanceId: instance.id, profile: { kind: 'notoken', id: 'alex' } },
        },
      });
    });
  });

  it('forgets an error when another installation is chosen', async () => {
    backend();
    const first = instanceFixture({ health: 'ready' });
    const second = instanceFixture({
      id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Creative',
      health: 'ready',
    });
    const { rerender } = render(
      <LaunchBar snapshot={chosen([first, second])} onOpenInstallations={vi.fn()} />,
    );
    launchFails = true;
    fireEvent.click(within(bar()).getByRole('button', { name: 'Play' }));
    expect(await within(bar()).findByRole('alert')).toBeVisible();
    rerender(<LaunchBar snapshot={chosen([second, first])} onOpenInstallations={vi.fn()} />);
    expect(within(bar()).getByText('Creative')).toBeVisible();
    expect(within(bar()).queryByRole('alert')).toBeNull();
  });

  it('installs a new installation and retries an unfinished install', async () => {
    const calls = backend();
    const { rerender } = render(
      <LaunchBar snapshot={chosen([instanceFixture()])} onOpenInstallations={vi.fn()} />,
    );
    expect(within(bar()).queryByRole('button', { name: 'Play' })).toBeNull();
    expect(within(bar()).queryByLabelText('Play as')).toBeNull();
    fireEvent.click(within(bar()).getByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'install_instance')?.args).toMatchObject({
        request: { payload: { instanceId: instanceFixture().id } },
      });
    });
    rerender(
      <LaunchBar
        snapshot={chosen([instanceFixture()], { recentOperations: [cancelledInstall()] })}
        onOpenInstallations={vi.fn()}
      />,
    );
    expect(within(bar()).getByRole('button', { name: 'Retry install' })).toBeEnabled();
  });

  it('repairs damaged files', async () => {
    const calls = backend();
    render(
      <LaunchBar
        snapshot={chosen([instanceFixture({ health: 'repair_required' })])}
        onOpenInstallations={vi.fn()}
      />,
    );
    fireEvent.click(within(bar()).getByRole('button', { name: 'Repair' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'repair_instance')).toBe(true);
    });
  });

  it('queues an install while another installation is busy', async () => {
    const calls = backend();
    const busy = { kind: 'install' as const, instanceId: 'other', operationId: 'op-9' };
    const { rerender } = render(
      <LaunchBar
        snapshot={chosen([instanceFixture()], { activeOperation: busy })}
        onOpenInstallations={vi.fn()}
      />,
    );
    fireEvent.click(within(bar()).getByRole('button', { name: 'Add to queue' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'install_instance')).toBe(true);
    });
    rerender(
      <LaunchBar
        snapshot={chosen([instanceFixture()], { activeOperation: busy, queue: [QUEUED] })}
        onOpenInstallations={vi.fn()}
      />,
    );
    expect(within(bar()).queryByRole('button', { name: 'Add to queue' })).toBeNull();
    expect(within(bar()).getByRole('status')).toHaveTextContent('In the queue');
    expect(within(bar()).getByTitle(/Queued: starts when/)).toBeVisible();
  });

  it('offline, plays installed versions and queues downloads for the connection', () => {
    backend();
    const { rerender } = render(
      <LaunchBar
        snapshot={chosen([instanceFixture({ health: 'ready' })], { network: 'offline' })}
        onOpenInstallations={vi.fn()}
      />,
    );
    expect(within(bar()).getByRole('button', { name: 'Play' })).toBeEnabled();
    rerender(
      <LaunchBar
        snapshot={chosen([instanceFixture()], { network: 'offline', queue: [QUEUED] })}
        onOpenInstallations={vi.fn()}
      />,
    );
    expect(within(bar()).queryByRole('button', { name: 'Add to queue' })).toBeNull();
    expect(within(bar()).getByRole('status')).toHaveTextContent('Waiting for internet');
  });

  it('shows the running game and its own install as a status, not as a button', () => {
    backend();
    const id = instanceFixture().id;
    const { rerender } = render(
      <LaunchBar
        snapshot={chosen([instanceFixture({ health: 'ready' })], {
          activeOperation: { kind: 'launch', instanceId: id, operationId: 'op-9' },
        })}
        onOpenInstallations={vi.fn()}
      />,
    );
    expect(within(bar()).getByRole('status')).toHaveTextContent('The game is running.');
    expect(within(bar()).queryByRole('button', { name: 'Play' })).toBeNull();
    expect(within(bar()).queryByLabelText('Play as')).toBeNull();
    rerender(
      <LaunchBar
        snapshot={chosen([instanceFixture()], {
          activeOperation: { kind: 'install', instanceId: id, operationId: 'op-1' },
        })}
        onOpenInstallations={vi.fn()}
      />,
    );
    expect(within(bar()).getByRole('status')).toHaveTextContent(/Install/);
    expect(within(bar()).queryByRole('button', { name: /^(Install|Retry install)$/ })).toBeNull();
  });

  it('shows Starting… while the launch is asked, and a second press sends nothing', async () => {
    const calls = backend();
    launchWaits = true;
    render(<LaunchBar snapshot={chosen([instanceFixture({ health: 'ready' })])} />);
    const play = within(bar()).getByRole('button', { name: 'Play' });
    // The launch bar's own Play: the stepped triangle.
    expect(play.querySelector('svg')?.innerHTML).toBe(iconPaths('playStep'));
    fireEvent.click(play);
    const starting = await within(bar()).findByRole('button', { name: 'Starting…' });
    expect(starting).toHaveAttribute('aria-busy', 'true');
    expect(starting).toHaveAttribute('aria-disabled', 'true');
    expect(starting).not.toBeDisabled();
    expect(starting.querySelector('svg')).toBeNull();
    fireEvent.click(starting);
    fireEvent.click(starting);
    expect(calls.filter((c) => c.cmd === 'launch_game')).toHaveLength(1);
  });

  it('shows the chosen player with their head, and the star only for the default', () => {
    backend();
    const instance = instanceFixture({ health: 'ready', profile: { kind: 'notoken', id: 'alex' } });
    const account = accountFixture({
      notokenProfiles: [
        { id: 'tester', name: 'Tester' },
        { id: 'alex', name: 'Alex' },
      ],
      defaultProfile: { kind: 'notoken', id: 'tester' },
    });
    const { rerender } = render(<LaunchBar snapshot={chosen([instance], { account })} />);
    const playAs = () => within(bar()).getByRole('combobox', { name: 'Play as' });
    expect(playAs()).toHaveTextContent('Alex');
    expect(playAs().querySelectorAll('svg')).toHaveLength(2);
    expect(playAs().innerHTML).not.toContain(iconPaths('star'));
    rerender(<LaunchBar snapshot={chosen([instanceFixture({ health: 'ready' })], { account })} />);
    expect(playAs()).toHaveTextContent('Tester');
    expect(playAs().innerHTML).toContain(iconPaths('star'));
  });

  it('runs its main action once when asked, for the chosen installation only', async () => {
    const calls = backend();
    const ready = instanceFixture({ health: 'ready' });
    const other = instanceFixture({
      id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Creative',
    });
    const launches = () => calls.filter((c) => c.cmd === 'launch_game').length;
    const installs = () => calls.filter((c) => c.cmd === 'install_instance').length;
    const at = Date.now();
    // Asked for an installation that is not the chosen one (yet): nothing runs.
    const { rerender } = render(
      <LaunchBar snapshot={chosen([ready, other])} request={{ instanceId: other.id, at }} />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(launches() + installs()).toBe(0);
    // It becomes the chosen one: its own main action runs, here Install.
    rerender(
      <LaunchBar snapshot={chosen([other, ready])} request={{ instanceId: other.id, at }} />,
    );
    await waitFor(() => {
      expect(installs()).toBe(1);
    });
    expect(calls.find((c) => c.cmd === 'install_instance')?.args).toMatchObject({
      request: { payload: { instanceId: other.id } },
    });
    // The same request never runs again, not even when the bar comes back to it.
    rerender(
      <LaunchBar snapshot={chosen([ready, other])} request={{ instanceId: other.id, at }} />,
    );
    rerender(
      <LaunchBar snapshot={chosen([other, ready])} request={{ instanceId: other.id, at }} />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(installs()).toBe(1);
    // A new request plays the chosen installed one.
    rerender(
      <LaunchBar
        snapshot={chosen([ready, other])}
        request={{ instanceId: ready.id, at: at + 1 }}
      />,
    );
    await waitFor(() => {
      expect(launches()).toBe(1);
    });
    // An old request (its installation was never chosen in time) is dropped.
    rerender(
      <LaunchBar
        snapshot={chosen([ready, other])}
        request={{ instanceId: ready.id, at: at - 60_000 }}
      />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(launches()).toBe(1);
  });

  it('shows an install of another installation in place of Play, with Cancel', async () => {
    const calls = backend();
    const ready = instanceFixture({ health: 'ready' });
    const other = instanceFixture({
      id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
      displayName: 'Creative',
      busy: true,
    });
    const view = (phase: 'downloading' | 'cancel_requested') =>
      chosen([ready, other], {
        activeOperation: { kind: 'install', instanceId: other.id, operationId: 'op-7' },
        operationProgress: {
          sessionEpoch: 'epoch-1',
          operationId: 'op-7',
          instanceId: other.id,
          kind: 'install',
          sequence: 1,
          revision: 1,
          phase,
          downloadedBytes: 203 * 1024 * 1024,
          totalDownloadBytes: 460 * 1024 * 1024,
          verifiedFiles: 1240,
          totalFiles: 3120,
          bytesPerSecond: 12 * 1024 * 1024,
          currentFiles: [],
          approval: null,
          timestamp: '',
        },
        queue: [{ ...QUEUED, instanceId: ready.id, kind: 'repair' }],
      });
    const { rerender } = render(<LaunchBar snapshot={view('downloading')} />);
    const bar = screen.getByRole('region', { name: 'Launch' });
    expect(within(bar).getByText('Creative')).toBeVisible();
    expect(within(bar).getByRole('status')).toHaveTextContent('Installation: downloading');
    expect(bar).toHaveTextContent('Installation: downloading, 44%');
    expect(bar).toHaveTextContent('203.0 MiB of 460.0 MiB, 12.0 MiB/s.');
    // How many files is in Downloads: here it was cut.
    expect(bar).not.toHaveTextContent('3,120 files');
    expect(within(bar).getByRole('progressbar', { name: 'Download progress' })).toHaveAttribute(
      'value',
      '44',
    );
    expect(within(bar).getByText('In queue: 1')).toBeVisible();
    expect(within(bar).queryByRole('button', { name: /Play/ })).toBeNull();
    fireEvent.click(within(bar).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'cancel_operation')?.args).toMatchObject({
        request: { payload: { operationId: 'op-7' } },
      });
    });
    rerender(<LaunchBar snapshot={view('cancel_requested')} />);
    expect(within(bar).getByRole('button', { name: 'Cancelling…' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
  });

  it('drops a request that came while another installation installs', async () => {
    const calls = backend();
    const ready = instanceFixture({ health: 'ready' });
    const other = instanceFixture({ id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0', busy: true });
    const at = Date.now();
    const installing = chosen([ready, other], {
      activeOperation: { kind: 'install', instanceId: other.id, operationId: 'op-7' },
    });
    const { rerender } = render(
      <LaunchBar snapshot={installing} request={{ instanceId: ready.id, at }} />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    // The install ends: Play comes back, and the old request does not run now.
    rerender(
      <LaunchBar snapshot={chosen([ready, other])} request={{ instanceId: ready.id, at }} />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.getByRole('button', { name: 'Play' })).toBeEnabled();
    expect(calls.filter((c) => c.cmd === 'launch_game')).toHaveLength(0);
  });

  it('shows an install while no installation is chosen', () => {
    backend();
    const other = instanceFixture({ busy: true });
    render(
      <LaunchBar
        snapshot={snapshotFixture({
          instances: [other],
          activeOperation: { kind: 'repair', instanceId: other.id, operationId: 'op-8' },
        })}
      />,
    );
    const bar = screen.getByRole('region', { name: 'Launch' });
    expect(within(bar).getByRole('status')).toHaveTextContent('Repair: reading version metadata');
    expect(within(bar).getByRole('button', { name: 'Cancel' })).toBeVisible();
  });

  it('opens Installations from other screens only', () => {
    backend();
    const open = vi.fn();
    const { rerender } = render(
      <LaunchBar snapshot={snapshotFixture()} onOpenInstallations={open} />,
    );
    expect(within(bar()).getByText('No installation selected')).toBeVisible();
    fireEvent.click(within(bar()).getByRole('button', { name: 'Open Installations' }));
    expect(open).toHaveBeenCalledOnce();
    fireEvent.click(rerenderChosen(rerender, open));
    expect(open).toHaveBeenCalledTimes(2);

    // On Installations itself the bar links nowhere.
    rerender(<LaunchBar snapshot={snapshotFixture()} />);
    expect(within(bar()).queryByRole('button')).toBeNull();
    rerender(<LaunchBar snapshot={chosen([instanceFixture({ health: 'ready' })])} />);
    expect(within(bar()).queryByRole('button', { name: /Survival/ })).toBeNull();
  });
});

/** Shows a chosen installation and returns the bar's button that opens Installations. */
function rerenderChosen(rerender: (ui: React.ReactElement) => void, open: () => void): HTMLElement {
  rerender(<LaunchBar snapshot={chosen([instanceFixture()])} onOpenInstallations={open} />);
  return within(bar()).getByRole('button', {
    name: 'Open Installations: Survival, Minecraft 1.21.1 · Not installed',
  });
}
