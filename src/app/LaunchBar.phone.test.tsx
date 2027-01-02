import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import { SIDEWAYS } from '../lib/phoneScreen';
import { instanceFixture, snapshotFixture } from '../test/fixtures';
import { LaunchBar } from './LaunchBar';

vi.mock('../features/instances/onPhone', () => ({ onPhone: () => true }));
vi.mock('../lib/phone', () => ({ onPhone: () => true }));

describe('LaunchBar on a phone', () => {
  it('offers the way back to the running game', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'phone_back_to_game') return true;
      if (cmd === 'worlds_state')
        return { preparing: null, hosting: null, guest: null, failed: null, maintenance: false };
      return null;
    });
    const instance = instanceFixture({ health: 'ready' });
    const run = {
      runId: 'r1',
      kind: 'game' as const,
      instanceId: instance.id,
      state: 'running' as const,
      startedAt: '2026-12-21T12:00:00Z',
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
    const snapshot = (windowOpened: boolean) =>
      snapshotFixture({
        instances: [instance],
        settings: { ...snapshotFixture().settings, selectedInstanceId: instance.id },
        currentRun: { ...run, windowOpened },
      });
    const { rerender } = render(
      <LaunchBar snapshot={snapshot(false)} onOpenInstallations={vi.fn()} />,
    );
    const bar = () => screen.getByRole('region', { name: /./ });
    // While the game is still starting there is nothing to go back to.
    expect(screen.queryByRole('button', { name: 'Back to game' })).toBeNull();
    rerender(<LaunchBar snapshot={snapshot(true)} onOpenInstallations={vi.fn()} />);
    fireEvent.click(within(bar()).getByRole('button', { name: 'Back to game' }));
    await waitFor(() => {
      expect(calls).toContain('phone_back_to_game');
    });
  });

  it.each([
    ['upright', false],
    ['on its side', true],
  ])('shows a figure where nobody is chosen, %s', async (_, side) => {
    mockIPC(() => null);
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: side && query === SIDEWAYS,
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    try {
      const instance = instanceFixture({ health: 'ready' });
      const snapshot = snapshotFixture({ instances: [instance] });
      snapshot.settings = { ...snapshot.settings, selectedInstanceId: instance.id };
      snapshot.account = { ...snapshot.account, defaultProfile: null };
      render(<LaunchBar snapshot={snapshot} />);
      const player = await screen.findByRole('combobox', { name: /Play as/ });
      expect(player.querySelector('svg')).not.toBeNull();
      expect(within(player).getByText(/No nick set/).className).toContain('visuallyHidden');
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('says what runs and where, with a cancel that is an icon', () => {
    mockIPC(() => null);
    const instance = instanceFixture({ displayName: 'Survival' });
    const snapshot = snapshotFixture({
      instances: [instance],
      activeOperation: { kind: 'repair', instanceId: instance.id, operationId: 'op-1' },
    });
    render(<LaunchBar snapshot={snapshot} />);
    expect(screen.getByRole('status')).toHaveTextContent(/^Repairing$/);
    expect(screen.getByText('Survival')).toBeVisible();
    const cancel = screen.getByRole('button', { name: 'Cancel' });
    expect(cancel).toHaveTextContent('');
    expect(cancel.querySelector('svg')).not.toBeNull();
  });
});
