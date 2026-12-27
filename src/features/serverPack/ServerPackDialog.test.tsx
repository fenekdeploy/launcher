import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { ServerPackPreview, ServerPackResult } from '../../lib/contracts';
import { ServerPackDialog } from './ServerPackDialog';

const ID = '0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e';

const preview: ServerPackPreview = {
  name: 'Survival',
  minecraft: '1.20.1',
  loader: { kind: 'forge', version: '47.4.29' },
  items: [
    { path: 'mods/create.jar', title: 'Create', side: 'both', sideFrom: 'jar', isMod: true },
    { path: 'mods/oculus.jar', title: 'Oculus', side: 'client', sideFrom: 'catalog', isMod: true },
    { path: 'mods/jei.jar', title: 'JEI', side: 'both', sideFrom: 'catalog', isMod: true },
  ],
  saves: [{ folder: 'Base' }],
  played: false,
  accounts: ['Host_Player'],
  heapMib: 4096,
  panelStart: 'run.sh',
};

function serve(results: ServerPackResult[]) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    if (cmd === 'server_pack_preview') return preview;
    if (cmd === 'server_pack_export') return results.shift();
    return null;
  });
  return calls;
}

const failed: ServerPackResult = {
  saved: true,
  fileName: 'Survival server.zip',
  again: 'again-1',
  made: {
    bytes: 1000,
    javaMajor: 17,
    panelStart: 'run.sh',
    check: {
      kind: 'failed',
      error: {
        code: 'GAME_CRASHED',
        message: 'The server stopped while it was starting.',
        retryable: false,
        diagnosticId: 'd',
      } as never,
      file: 'mods/jei.jar',
      modName: 'JEI',
    },
  },
};

describe('ServerPackDialog', () => {
  it('sends the choices, keeps client-only mods off and takes a failing mod off again', async () => {
    const calls = serve([
      failed,
      {
        ...failed,
        again: 'again-2',
        made: {
          bytes: 1000,
          javaMajor: 17,
          panelStart: 'run.sh',
          check: { kind: 'started', seconds: 20 },
        },
      },
    ]);
    render(
      <ServerPackDialog
        source={{ kind: 'instance', id: ID }}
        members={['A_Friend']}
        onClose={vi.fn()}
      />,
    );
    expect(
      await screen.findByText('Mods going on the server: 2 of 3. Game-only mods: 1.'),
    ).toBeInTheDocument();
    expect(screen.getByRole('checkbox', { name: /Oculus/ })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: /A_Friend/ }));
    fireEvent.click(screen.getByRole('checkbox', { name: /EULA/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Save as zip' }));

    const remove = await screen.findByRole('button', {
      name: 'Remove JEI from the server and export again',
    });
    const exports = () =>
      calls.filter((c) => c.cmd === 'server_pack_export').map((c) => c.args.payload);
    const first = exports()[0] as Record<string, unknown>;
    expect(first.again).toBeNull();
    expect(first.folder).toBe(false);
    const request = first.request as Record<string, unknown>;
    expect(request.removed).toEqual([]);
    expect(request.eula).toBe(true);
    expect(request.heapMib).toBe(4096);
    expect(request.players).toEqual([{ name: 'Host_Player', own: true }]);
    expect(request.readme).toContain('Java {java}');
    expect(request.readme).toContain('Minecraft 1.20.1 · Forge 47.4.29');

    fireEvent.click(remove);
    await waitFor(() => {
      expect(screen.getByText(/The server started/)).toBeInTheDocument();
    });
    const second = exports()[1] as Record<string, unknown>;
    expect(second.again).toBe('again-1');
    expect((second.request as Record<string, unknown>).removed).toEqual(['mods/jei.jar']);
  });

  it('makes an offline server for the players ticked and typed in', async () => {
    const calls = serve([{ ...failed, made: null, saved: false, fileName: null, again: null }]);
    render(<ServerPackDialog source={{ kind: 'instance', id: ID }} onClose={vi.fn()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Without a license (offline)' }));
    const name = screen.getByRole('textbox', { name: 'Player’s nick' });
    const add = screen.getByRole('button', { name: 'Add' });
    fireEvent.change(name, { target: { value: 'no spaces!' } });
    expect(add).toBeDisabled();
    fireEvent.change(name, { target: { value: 'Old_Friend' } });
    fireEvent.click(add);
    expect(screen.getByRole('checkbox', { name: 'Old_Friend' })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'To a folder' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'server_pack_export')).toBe(true);
    });
    const payload = calls.find((c) => c.cmd === 'server_pack_export')?.args.payload as {
      request: Record<string, unknown>;
    };
    expect(payload.request.access).toBe('offline');
    expect(payload.request.players).toEqual([
      { name: 'Host_Player', own: true },
      { name: 'Old_Friend', own: false },
    ]);
  });

  it('says why an installation cannot be a server', async () => {
    mockIPC((cmd) => {
      if (cmd === 'server_pack_preview')
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error
        throw {
          code: 'INVALID_INPUT',
          message: 'A server pack needs Fabric, Quilt, Forge or NeoForge.',
        };
      return null;
    });
    render(<ServerPackDialog source={{ kind: 'instance', id: ID }} onClose={vi.fn()} />);
    expect(
      await screen.findByText(/This installation can’t be a server: A server pack needs Fabric/),
    ).toBeInTheDocument();
  });
});
