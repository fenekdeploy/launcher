import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { Mine, MineShared } from '../../../lib/contracts';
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
    // No requests: no empty block for them.
    await waitFor(() => {
      expect(screen.queryByRole('heading', { name: 'My requests' })).toBeNull();
    });
  });

  it('shows one empty block when nothing is shared, waits or was asked for', async () => {
    mockIPC((cmd) => {
      if (cmd === 'mods_mine') return { shared: [], ready: [] };
      if (cmd === 'mods_imports') return [];
      return null;
    });
    render(<MineSection onShare={vi.fn()} onOpen={vi.fn()} />);
    expect(
      await screen.findByRole('region', { name: 'You haven’t shared anything yet.' }),
    ).toBeVisible();
    expect(screen.getAllByRole('heading')).toHaveLength(1);
  });

  it('hides a pack once however often it is pressed, and says when that fails', async () => {
    const listed: Mine = {
      shared: mine.shared.slice(0, 1).map((row): MineShared => ({
        ...row,
        status: 'ready',
        who: 'all',
        code: null,
        changed: false,
      })),
      ready: [],
    };
    let hides = 0;
    mockIPC((cmd) => {
      if (cmd === 'mods_mine') return listed;
      if (cmd === 'mods_imports') return [];
      if (cmd === 'mods_pack_hidden') {
        hides += 1;
        return Promise.reject(new Error('the catalog is away'));
      }
      return null;
    });
    render(<MineSection onShare={vi.fn()} onOpen={vi.fn()} />);
    const row = (await screen.findByText('Sky and Magic')).closest('li') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: 'More' }));
    const hide = within(row).getByRole('menuitem', { name: 'Hide from the catalog' });
    fireEvent.click(hide);
    fireEvent.click(hide);
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(hides).toBe(1);
  });
});
