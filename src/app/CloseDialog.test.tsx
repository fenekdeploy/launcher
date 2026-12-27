import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import { CloseDialog } from './CloseDialog';

const ROOM = '7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';

function backend({ settingsRefused = false } = {}) {
  const calls: unknown[] = [];
  mockIPC(
    (cmd, args) => {
      const payload = (args as { request?: { payload?: unknown } } | undefined)?.request?.payload;
      if (cmd === 'set_app_settings') {
        calls.push(['settings', payload]);
        if (settingsRefused) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with its error's shape
          throw {
            code: 'SETTINGS_READ_ONLY',
            message: 'Settings are read-only.',
            retryable: false,
          };
        }
      }
      if (cmd === 'window_to_background') calls.push(['background']);
      if (cmd === 'request_quit') {
        calls.push(['quit', (payload as { action: string }).action]);
        return { status: 'quitting' };
      }
      if (cmd === 'worlds_state') {
        return {
          preparing: null,
          guest: null,
          failed: null,
          maintenance: false,
          hosting: {
            room: ROOM,
            world: 'w1',
            phase: 'ready',
            players: ['Host_Player', 'Guest_One'],
            ended: null,
            reopening: false,
            clean: null,
          },
        };
      }
      if (cmd === 'worlds_rooms') {
        return [
          {
            id: ROOM,
            name: 'Our base',
            minecraft: '1.21.4',
            ownerNick: 'Host_Player',
            maxPlayers: 8,
            icon: { key: 'oak_log', ground: '#dcefe2' },
          },
        ];
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  return calls;
}

async function ask(hosting: boolean) {
  await act(async () => {
    await emit('close_requested', { hosting });
  });
}

describe('CloseDialog', () => {
  it('asks the first time what keeps working, and keeps the launcher in the tray', async () => {
    const calls = backend();
    render(<CloseDialog settings={{ tray: true }} macos={false} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    await ask(false);
    const dialog = await screen.findByRole('dialog', {
      name: 'Keep the launcher running in the background?',
    });
    for (const line of [
      'Friends’ messages and calls',
      'Friend requests',
      'Tray icon: open the launcher or quit',
    ]) {
      expect(within(dialog).getByText(line)).toBeVisible();
    }
    const keep = within(dialog).getByRole('button', { name: 'Keep in background' });
    expect(keep).toHaveFocus();
    fireEvent.click(keep);
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(calls).toEqual([['settings', { closeWindow: 'tray' }], ['background']]);
  });

  it('still does what was answered when the settings cannot be written', async () => {
    const calls = backend({ settingsRefused: true });
    render(<CloseDialog settings={{ tray: true }} macos={false} />);
    await ask(false);
    const dialog = await screen.findByRole('dialog');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Keep in background' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(calls).toEqual([['settings', { closeWindow: 'tray' }], ['background']]);
    await ask(false);
    fireEvent.click(
      within(await screen.findByRole('dialog')).getByRole('button', { name: 'Quit completely' }),
    );
    await waitFor(() => {
      expect(calls.slice(2)).toEqual([
        ['settings', { closeWindow: 'quit' }],
        ['quit', 'quit'],
      ]);
    });
  });

  it('says the menu bar on macOS, and quitting remembers to quit', async () => {
    const calls = backend();
    render(<CloseDialog settings={{ tray: true }} macos />);
    await ask(false);
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('Menu bar icon: open the launcher or quit')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Quit completely' }));
    await waitFor(() => {
      expect(calls).toEqual([
        ['settings', { closeWindow: 'quit' }],
        ['quit', 'quit'],
      ]);
    });
  });

  it('shows the open world and who plays, keeps it open and remembers only when told', async () => {
    const calls = backend();
    render(<CloseDialog settings={{ tray: true }} macos={false} />);
    await ask(true);
    const dialog = await screen.findByRole('dialog', { name: 'Your world is open to friends' });
    expect(await within(dialog).findByText('Our base')).toBeVisible();
    expect(within(dialog).getByText('Open: 2 of 8 playing')).toBeVisible();
    // The guests, not the host.
    expect(within(dialog).getByText('Guest_One')).toBeVisible();
    expect(within(dialog).queryByText('Host_Player')).toBeNull();
    expect(
      within(dialog).getByText(/empty world closes on its own after 30 minutes/),
    ).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Keep the world open' }));
    await waitFor(() => {
      expect(calls).toEqual([['background']]);
    });

    await ask(true);
    const again = await screen.findByRole('dialog');
    fireEvent.click(within(again).getByRole('checkbox', { name: 'Don’t ask again' }));
    fireEvent.click(within(again).getByRole('button', { name: 'Keep the world open' }));
    await waitFor(() => {
      expect(calls.slice(1)).toEqual([['settings', { askWhenHosting: false }], ['background']]);
    });
  });

  it('closes the world and quits only from its own button; Escape changes nothing', async () => {
    const calls = backend();
    render(<CloseDialog settings={{ tray: false }} macos={false} />);
    await ask(true);
    const dialog = await screen.findByRole('dialog');
    // Without a tray the launcher stays in the background unseen: it says how to return.
    expect(within(dialog).getByText(/[Oo]pen it again to get back/)).toBeVisible();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(calls).toEqual([]);
    await ask(true);
    fireEvent.click(
      within(await screen.findByRole('dialog')).getByRole('button', {
        name: 'Close world and quit',
      }),
    );
    await waitFor(() => {
      expect(calls).toEqual([['quit', 'stop_and_quit']]);
    });
  });
});
