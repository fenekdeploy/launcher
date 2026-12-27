import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import { ipc } from '../../lib/ipc';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { PlayElsewhere } from './PlayElsewhere';

const source = instanceFixture({
  id: '11111111-1111-4111-8111-111111111111',
  displayName: 'Modded',
  versionId: '1.21.1',
  health: 'ready',
  loader: { kind: 'fabric', version: '0.16.0' },
});
const newer = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Vanilla',
  versionId: '1.21.4',
  health: 'ready',
});
const older = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Old',
  versionId: '1.12.2',
  health: 'ready',
});

describe('PlayElsewhere', () => {
  it('leaves out an older game, warns of missing mods, then copies and plays', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'world_targets')
        return [
          { instanceId: older.id, newer: true },
          { instanceId: newer.id, newer: false },
        ];
      if (cmd === 'world_copy') return 'Base (2)';
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'mods_check') return [];
      if (cmd === 'launch_game') return { runId: 'r' };
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    let closed = false;
    render(
      <PlayElsewhere
        instance={source}
        world="Base"
        instances={[source, newer, older]}
        onClose={() => {
          closed = true;
        }}
      />,
    );
    const old = await screen.findByRole('radio', { name: 'Old · Minecraft 1.12.2' });
    expect(old).toBeDisabled();
    expect(old).toHaveAccessibleDescription('This world is from a newer version');
    expect(screen.getByRole('radio', { name: /^Vanilla/ })).toBeChecked();
    expect(screen.getByText(/That installation doesn't/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(closed).toBe(true);
    });
    expect(calls.find((c) => c.cmd === 'world_copy')?.args).toMatchObject({
      request: { payload: { instanceId: source.id, save: 'Base', to: newer.id } },
    });
    expect(calls.find((c) => c.cmd === 'launch_game')?.args).toMatchObject({
      request: { payload: { instanceId: newer.id, world: 'Base (2)' } },
    });
  });

  it('leaves out an installation that is not ready, keeps a refusal in sight and plays the same copy again', async () => {
    const fresh = instanceFixture({
      id: '44444444-4444-4444-8444-444444444444',
      displayName: 'Fresh',
      versionId: '1.21.4',
      health: 'not_installed',
    });
    const calls: string[] = [];
    let refuse = true;
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'world_targets')
        return [
          { instanceId: fresh.id, newer: false },
          { instanceId: newer.id, newer: false },
        ];
      if (cmd === 'world_copy') return 'Base (2)';
      if (cmd === 'set_app_settings') return snapshotFixture().settings;
      if (cmd === 'mods_check') return [];
      if (cmd === 'launch_game') {
        if (refuse) {
          refuse = false;
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error
          throw { code: 'NETWORK_ERROR', message: 'offline', retryable: true };
        }
        return { runId: 'r' };
      }
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    let closed = false;
    render(
      <PlayElsewhere
        instance={source}
        world="Base"
        instances={[source, fresh, newer]}
        onClose={() => {
          closed = true;
        }}
      />,
    );
    const notReady = await screen.findByRole('radio', { name: /^Fresh/ });
    expect(notReady).toBeDisabled();
    expect(notReady).toHaveAccessibleDescription('Not installed yet, or needs a repair');
    expect(screen.getByRole('radio', { name: /^Vanilla/ })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await screen.findByRole('alert');
    expect(closed).toBe(false);
    expect(calls).not.toContain('set_app_settings');
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(closed).toBe(true);
    });
    expect(calls.filter((c) => c === 'world_copy')).toHaveLength(1);
    expect(calls.filter((c) => c === 'launch_game')).toHaveLength(2);
    expect(calls).toContain('set_app_settings');
  });

  it('stays open and chooses nothing when the start is stopped at a question', async () => {
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'world_targets') return [{ instanceId: newer.id, newer: false }];
      if (cmd === 'world_copy') return 'Base (2)';
      if (cmd === 'get_app_snapshot') return snapshotFixture();
      return null;
    });
    const launch = vi.spyOn(ipc, 'launchWorld').mockResolvedValue(null);
    const onClose = vi.fn();
    render(
      <PlayElsewhere
        instance={source}
        world="Base"
        instances={[source, newer]}
        onClose={onClose}
      />,
    );
    const play = screen.getByRole('button', { name: 'Play' });
    await waitFor(() => {
      expect(play).toBeEnabled();
    });
    fireEvent.click(play);
    await waitFor(() => {
      expect(launch).toHaveBeenCalled();
      expect(play).not.toHaveAttribute('aria-disabled');
    });
    expect(calls).not.toContain('set_app_settings');
    expect(onClose).not.toHaveBeenCalled();
    launch.mockRestore();
  });
});
