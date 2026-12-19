import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { GameAddFile } from './GameAddFile';
import { type GameAddOutcome, pickForGame } from './gameAdd';

const INSTANCE_ID = '22222222-2222-4222-8222-222222222222';

describe('adding a file for the game that runs', () => {
  it('goes back to the game once a pack is added', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'phone_pick_game_file') return { added: 'Faithful.zip' };
      return true;
    });

    const outcome = await pickForGame({ instanceId: INSTANCE_ID, folder: 'resourcepacks' });

    expect(outcome).toBeNull();
    expect(calls[0]?.args).toMatchObject({ instanceId: INSTANCE_ID, folder: 'resourcepacks' });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'phone_back_to_game')).toBe(true);
    });
  });

  it('keeps a refusal in the launcher with a way to pick another file', async () => {
    let tries = 0;
    const calls: string[] = [];
    mockIPC((cmd) => {
      calls.push(cmd);
      if (cmd === 'phone_pick_game_file') {
        tries += 1;
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
        if (tries === 1) throw { code: 'invalidInput', message: 'This file isn’t a shader pack.' };
        return { added: 'BSL.zip' };
      }
      return true;
    });

    const first = await pickForGame({ instanceId: INSTANCE_ID, folder: 'shaderpacks' });
    expect(first?.error).toBeDefined();
    expect(calls).not.toContain('phone_back_to_game');

    let shown: GameAddOutcome | null = first;
    const { rerender } = render(
      <GameAddFile
        outcome={shown}
        onChange={(next) => {
          shown = next;
        }}
      />,
    );
    expect(screen.getByRole('dialog', { name: 'Couldn’t add the file' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Choose another' }));
    await waitFor(() => {
      expect(shown).toBeNull();
    });
    rerender(<GameAddFile outcome={shown} onChange={() => undefined} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(calls).toContain('phone_back_to_game');
  });
});
