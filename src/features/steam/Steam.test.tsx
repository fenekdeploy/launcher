import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import markSvg from '../../../shared/brand/mark.svg?raw';
import type { SteamOutcome, SteamState } from '../../lib/contracts';
import { stripStickerHalo } from './covers';
import { SteamDialog } from './SteamDialog';
import { SteamOffer } from './SteamOffer';
import { steamStateOf } from './useSteamState';

const ID = '0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e';

function steam(overrides: Partial<SteamState> = {}): SteamState {
  return {
    found: true,
    running: false,
    canClose: true,
    instances: [],
    launcher: false,
    stale: 0,
    steamos: false,
    unreadable: false,
    ...overrides,
  };
}

function serve(answers: SteamOutcome[], state: SteamState = steam(), offer = false) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'get_app_info') return { os: 'linux' };
    if (cmd === 'steam_state') return state;
    if (cmd === 'steam_offer') return offer;
    if (cmd === 'steam_add' || cmd === 'steam_remove' || cmd === 'steam_fix')
      return answers.shift() ?? 'done';
    return null;
  });
  return calls;
}

const target = {
  instanceId: ID,
  name: 'Survival',
  label: 'Minecraft 1.21.1',
  mark: {
    kind: 'look' as const,
    look: { kind: 'art' as const, key: 'grass_block' as const, ground: null },
  },
};

describe('SteamDialog', () => {
  it('closes Steam only with the press that says so, and says what went wrong', async () => {
    const calls = serve(['steamOpen', 'done']);
    const onDone = vi.fn();
    render(
      <SteamDialog
        target={target}
        mode="add"
        steam={steam({ running: true })}
        onDone={onDone}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByText('Steam will quickly restart to update your library.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Close Steam and add' }));
    expect(
      await screen.findByText('Steam didn’t close. Quit it yourself, then try again.'),
    ).toBeVisible();
    expect(calls.find((c) => c.cmd === 'steam_add')?.args).toMatchObject({
      instanceId: ID,
      close: true,
    });
    fireEvent.click(screen.getByRole('button', { name: 'Close Steam and add' }));
    await waitFor(() => {
      expect(onDone).toHaveBeenCalledWith(
        '"Survival" is now in Steam. Look for its tile under "Non-Steam".',
      );
    });
  });

  it('takes a tile out and leaves a list it does not understand as it is', async () => {
    serve(['unreadable']);
    render(
      <SteamDialog
        target={target}
        mode="remove"
        steam={steam()}
        onDone={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByText('Remove "Survival" from Steam?')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Remove from Steam' }));
    expect(
      await screen.findByText('Steam’s game list looks unusual, so the launcher didn’t change it.'),
    ).toBeVisible();
  });

  it('asks a Mac player to quit Steam', () => {
    serve([]);
    render(
      <SteamDialog
        target={target}
        mode="add"
        steam={steam({ running: true, canClose: false })}
        onDone={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByText('Quit Steam first, or it won’t keep the change.')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Add to Steam' })).toBeVisible();
  });
});

describe('SteamOffer', () => {
  it('offers the launcher once on SteamOS and remembers "Don\'t ask"', async () => {
    const calls = serve([], steam({ steamos: true }), true);
    render(<SteamOffer />);
    expect(await screen.findByText('Add the launcher to Steam?')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Don’t ask again' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(calls.filter((c) => c.cmd === 'steam_offer').map((c) => c.args)).toEqual([
      { decline: false },
      { decline: true },
    ]);
  });

  it('offers to point moved tiles at the launcher', async () => {
    const calls = serve(['done'], steam({ stale: 2 }));
    render(<SteamOffer />);
    expect(await screen.findByText(/2 tiles in Steam can’t find it/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Fix the tiles' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(calls.some((c) => c.cmd === 'steam_fix')).toBe(true);
  });

  it('says nothing without Steam', async () => {
    const calls = serve([], steam({ found: false }), true);
    render(<SteamOffer />);
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'steam_state')).toBe(true);
    });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(calls.some((c) => c.cmd === 'steam_offer')).toBe(false);
  });
});

describe('steamStateOf', () => {
  it('takes only the core state shape', () => {
    expect(steamStateOf(steam())).toEqual(steam());
    for (const junk of [null, 'x', {}, { found: 'yes', instances: [] }, { found: true }]) {
      expect(steamStateOf(junk)).toBeNull();
    }
  });
});

describe('stripStickerHalo', () => {
  it('removes the cream outer sticker path from the brand mark while keeping its silhouette', () => {
    expect(markSvg).toContain('fill="#faf4e4"');
    const stripped = stripStickerHalo(markSvg);
    expect(stripped).not.toContain('fill="#faf4e4"');
    expect(stripped).toContain('id="outer-contour"');
    expect(stripStickerHalo('<svg><rect width="10" height="10"/></svg>')).toBe(
      '<svg><rect width="10" height="10"/></svg>',
    );
  });
});
