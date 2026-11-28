import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { PlayElsewhere } from './PlayElsewhere';

const source = instanceFixture({
  id: '11111111-1111-4111-8111-111111111111',
  displayName: 'Modded',
  versionId: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.0' },
});
const newer = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Vanilla',
  versionId: '1.21.4',
});
const older = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Old',
  versionId: '1.12.2',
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
});
