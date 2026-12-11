import { fireEvent, render, screen } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { Mine } from '../../../lib/contracts';
import { MineSection } from './MineSection';

const INSTANCE = '22222222-2222-4222-8222-222222222222';

const mine: Mine = {
  shared: [
    {
      project: '0a0a0a0a-0000-4000-8000-000000000001',
      title: 'Sky and Magic',
      kind: 'modpack',
      who: 'friends',
      status: 'room',
      downloads: 0,
      icon: null,
      checking: false,
      latest: null,
      code: 'K7QM3XRP',
      instanceId: INSTANCE,
      path: null,
      changed: true,
    },
    {
      project: '0a0a0a0a-0000-4000-8000-000000000002',
      title: 'Super Sword',
      kind: 'mod',
      who: 'all',
      status: 'unlisted',
      downloads: 12,
      icon: null,
      checking: true,
      latest: '1.1',
      code: null,
      instanceId: null,
      path: null,
      changed: false,
    },
  ],
  ready: [
    {
      kind: 'resourcepack',
      title: 'Dark Grass',
      instanceId: INSTANCE,
      path: 'resourcepacks/dark-grass.zip',
      files: 0,
      own: 0,
      size: 2_000_000,
    },
  ],
};

describe('MineSection', () => {
  it('lists what was shared, offers the update of a changed pack and shares the rest', async () => {
    mockIPC((cmd) => {
      if (cmd === 'mods_mine') return mine;
      if (cmd === 'mods_imports') return [];
      return null;
    });
    const onShare = vi.fn();
    render(<MineSection onShare={onShare} onOpen={vi.fn()} />);
    expect(await screen.findByText('Sky and Magic')).toBeVisible();
    expect(screen.getByText('Changed')).toBeVisible();
    expect(screen.getByText('Being checked')).toBeVisible();
    expect(screen.getByText('Mod · 1.1 · 12 installs')).toBeVisible();
    // Only the changed pack has its own update button.
    fireEvent.click(screen.getByRole('button', { name: /Update/ }));
    expect(onShare).toHaveBeenLastCalledWith({ instanceId: INSTANCE, path: null });
    fireEvent.click(screen.getByRole('button', { name: /^Share/ }));
    expect(onShare).toHaveBeenLastCalledWith({
      instanceId: INSTANCE,
      path: 'resourcepacks/dark-grass.zip',
    });
    expect(screen.getByRole('heading', { name: 'My requests' })).toBeVisible();
  });
});
