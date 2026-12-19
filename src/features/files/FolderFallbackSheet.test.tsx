import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { FolderFallback } from '../../lib/contracts';
import { ipc } from '../../lib/ipc';
import { FolderFallbackSheet } from './FolderFallbackSheet';

const INSTANCE_ID = '22222222-2222-4222-8222-222222222222';
const WORLD_ID = '33333333-3333-4333-8333-333333333333';

describe('FolderFallbackSheet', () => {
  it('stays closed when open_instance_folder opens directly (returns null)', async () => {
    mockIPC((cmd) => {
      if (cmd === 'open_instance_folder') return null;
      return null;
    });

    render(<FolderFallbackSheet />);
    await act(async () => {
      await ipc.openInstanceFolder(INSTANCE_ID, undefined, 'mods');
    });

    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('shows mods fallback sheet and imports a .jar mod via phone_pick_game_file', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    const fallback: FolderFallback = {
      instanceId: INSTANCE_ID,
      worldId: null,
      targetName: 'Create Tech',
      folder: 'mods',
      subpath: 'mods',
    };
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'open_instance_folder') return fallback;
      if (cmd === 'phone_pick_game_file') return { added: 'create-1.21.1.jar' };
      return null;
    });

    render(<FolderFallbackSheet />);
    await act(async () => {
      await ipc.openInstanceFolder(INSTANCE_ID, undefined, 'mods');
    });

    expect(screen.getByRole('dialog', { name: 'Mods folder' })).toBeInTheDocument();
    expect(screen.getByLabelText('Fenek Launcher / Create Tech / mods')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Add a .jar file from phone' }));

    await waitFor(() => {
      expect(screen.getByText('Added as create-1.21.1.jar.')).toBeInTheDocument();
    });
    expect(calls.find((c) => c.cmd === 'phone_pick_game_file')?.args).toMatchObject({
      instanceId: INSTANCE_ID,
      folder: 'mods',
    });
  });

  it('shows game folder fallback with copy path and closes when retry succeeds', async () => {
    let attempts = 0;
    const fallback: FolderFallback = {
      instanceId: INSTANCE_ID,
      worldId: null,
      targetName: 'Survival',
      folder: null,
      subpath: '',
    };
    mockIPC((cmd) => {
      if (cmd === 'open_instance_folder') {
        attempts += 1;
        return attempts === 1 ? fallback : null;
      }
      return null;
    });
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    render(<FolderFallbackSheet />);
    await act(async () => {
      await ipc.openInstanceFolder(INSTANCE_ID, undefined, null);
    });

    expect(screen.getByRole('dialog', { name: 'Game folder' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Copy path' }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('Fenek Launcher / Survival');
      expect(screen.getByRole('button', { name: 'Copied' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Try opening again' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(attempts).toBe(2);
  });

  it('shows fallback sheet for a local world folder and retries worlds_open_folder', async () => {
    let attempts = 0;
    const fallback: FolderFallback = {
      instanceId: null,
      worldId: WORLD_ID,
      targetName: 'Home World',
      folder: null,
      subpath: '',
    };
    mockIPC((cmd) => {
      if (cmd === 'worlds_open_folder') {
        attempts += 1;
        return attempts === 1 ? fallback : null;
      }
      return null;
    });

    render(<FolderFallbackSheet />);
    await act(async () => {
      await ipc.worldsOpenFolder(WORLD_ID);
    });

    expect(screen.getByRole('dialog', { name: 'Game folder' })).toBeInTheDocument();
    expect(screen.getByLabelText('Fenek Launcher / Home World')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Try opening again' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(attempts).toBe(2);
  });
});
