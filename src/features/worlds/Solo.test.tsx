import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { WorldsSolo, WorldsState } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { SoloBand } from './Solo';

const ME = '11111111-1111-4111-8111-111111111111';
const FRIEND = '22222222-2222-4222-8222-222222222222';
const ROOM = '6f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';
const instance = instanceFixture({ versionId: '1.21.4', launcherSkins: true });

const idle: WorldsState = {
  preparing: null,
  hosting: null,
  guest: null,
  failed: null,
  maintenance: false,
};

function withSolo(solo: Partial<WorldsSolo>): WorldsState {
  return {
    ...idle,
    solo: {
      instanceId: instance.id,
      reach: 'linked',
      world: { folder: 'New World', name: 'My island' },
      open: null,
      opening: false,
      failed: null,
      notInCatalog: [],
      limit: 8,
      ...solo,
    },
  };
}

type Call = { cmd: string; args: Record<string, unknown> };

function answer(): Call[] {
  const calls: Call[] = [];
  mockIPC(
    (cmd, args) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: payload });
      switch (cmd) {
        case 'friends_state':
          return {
            signedIn: true,
            connected: true,
            me: { id: ME, nick: 'Host_Player' },
            friends: [{ id: FRIEND, nick: 'Guest_One', at: 1, online: true, playing: null }],
            incoming: [],
            outgoing: [],
            blocked: [],
            rooms: [],
            unread: 0,
            visible: true,
            sanction: null,
            problem: null,
          };
        case 'worlds_solo_open':
          return ROOM;
        case 'worlds_invite':
          return {
            invite: { id: 'i', created: 1, expires: 2, maxUses: 1, uses: 0 },
            code: 'abcdefghijklmnopqrstuv',
          };
        case 'friends_open_direct':
          return 'chat-1';
        case 'friends_send':
          return { id: 1, room: 'chat-1', sender: ME, body: '', created: 1 };
        case 'update_instance_settings':
          return { ...instance, launcherSkins: true };
        case 'plugin:event|listen':
          return 1;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  return calls;
}

const called = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd);

afterEach(cleanup);

describe('SoloBand', () => {
  it('opens the world only when a friend is invited, with a one-time code', async () => {
    const calls = answer();
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    expect(screen.getByText('You’re in “⁨My island⁩”')).toBeInTheDocument();
    expect(screen.getByText('Single player · Minecraft 1.21.4')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
    expect(await screen.findByRole('dialog', { name: 'Invite to the world' })).toBeInTheDocument();
    // Showing the window opens nothing yet.
    expect(called(calls, 'worlds_solo_open')).toHaveLength(0);
    fireEvent.click(await screen.findByRole('button', { name: 'Invite Guest_One' }));
    await waitFor(() => {
      expect(called(calls, 'friends_send')[0]?.args).toEqual({
        room: 'chat-1',
        body: '🌍 world abcdefghijklmnopqrstuv',
      });
    });
    expect(called(calls, 'worlds_solo_open')).toHaveLength(1);
    expect(called(calls, 'worlds_invite')[0]?.args).toEqual({ room: ROOM, hours: 24, uses: 1 });
  });

  it('shows who came and closes the world for friends', async () => {
    const calls = answer();
    const at = new Date(2026, 10, 7, 21, 50).getTime();
    render(
      <SoloBand
        state={withSolo({
          open: { room: ROOM, folder: 'New World', players: ['Guest_One'], backupAt: at },
        })}
        instances={[instance]}
      />,
    );
    expect(screen.getByText('“⁨My island⁩” is open to friends')).toBeInTheDocument();
    expect(screen.getByText('1 player: Guest_One')).toBeInTheDocument();
    expect(screen.getByText(/^World backup: /)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Close to friends' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_solo_close')).toHaveLength(1);
    });
  });

  it('offers only to turn the launcher mod on when it is off', async () => {
    const calls = answer();
    const off = { ...instance, launcherSkins: false };
    render(<SoloBand state={withSolo({ reach: 'mod_off', world: null })} instances={[off]} />);
    expect(screen.getByText('You need the launcher mod to invite friends')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Invite friends' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Turn on' }));
    expect(
      await screen.findByText('The launcher mod is on. Restart the game to invite friends.'),
    ).toBeInTheDocument();
    const request = called(calls, 'update_instance_settings')[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(request.payload).toMatchObject({ instanceId: off.id, launcherSkins: true });
  });

  it('says nothing for a demo, a version without the mod or the menu', () => {
    answer();
    const { container, rerender } = render(
      <SoloBand state={withSolo({ reach: 'unsupported', world: null })} instances={[instance]} />,
    );
    expect(container).toBeEmptyDOMElement();
    rerender(<SoloBand state={withSolo({ world: null })} instances={[instance]} />);
    expect(container).toBeEmptyDOMElement();
    rerender(<SoloBand state={idle} instances={[instance]} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('names the mods friends could not install and allows opening anyway', async () => {
    const calls = answer();
    render(
      <SoloBand
        state={withSolo({ notInCatalog: ['my-private-tweaks-1.4.jar', 'shaderfix-beta.jar'] })}
        instances={[instance]}
      />,
    );
    expect(
      screen.getByRole('region', { name: 'Friends can’t install these mods automatically' }),
    ).toBeInTheDocument();
    expect(screen.getByText('my-private-tweaks-1.4.jar')).toBeInTheDocument();
    expect(screen.getByText('shaderfix-beta.jar')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Invite friends' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show files' }));
    await waitFor(() => {
      const request = called(calls, 'open_instance_folder')[0]?.args.request as {
        payload: Record<string, unknown>;
      };
      expect(request.payload).toEqual({ instanceId: instance.id, folder: 'mods' });
    });
    // Opening anyway sends manualMods: true to worlds_solo_open.
    fireEvent.click(screen.getByRole('button', { name: 'Open anyway' }));
    expect(await screen.findByRole('dialog', { name: 'Invite to the world' })).toBeInTheDocument();
    fireEvent.click(await screen.findByRole('button', { name: 'Invite Guest_One' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_solo_open')[0]?.args).toEqual({ manualMods: true });
    });
  });

  it('hard-blocks harmful mods without an Open anyway option', () => {
    answer();
    render(
      <SoloBand
        state={withSolo({ harmfulMods: ['bad-mod.jar'], notInCatalog: ['other.jar'] })}
        instances={[instance]}
      />,
    );
    expect(
      screen.getByRole('region', { name: 'These mods are blocked as harmful' }),
    ).toBeInTheDocument();
    expect(screen.getByText('bad-mod.jar')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open anyway' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Invite friends' })).toBeNull();
  });

  it('keeps an open world open even if its mods are named', () => {
    answer();
    render(
      <SoloBand
        state={withSolo({
          notInCatalog: ['x.jar'],
          open: { room: ROOM, folder: 'New World', players: [], backupAt: null },
        })}
        instances={[instance]}
      />,
    );
    expect(screen.getByRole('button', { name: 'Close to friends' })).toBeInTheDocument();
  });

  it('tells why opening failed', () => {
    answer();
    render(<SoloBand state={withSolo({ failed: 'solo_bind' })} instances={[instance]} />);
    expect(screen.getByRole('alert')).toHaveTextContent(
      'The game couldn’t open the world to friends.',
    );
  });

  it('says on a phone how many friends it lets in, and that the game slows', () => {
    answer();
    render(<SoloBand state={withSolo({ limit: 2 })} instances={[instance]} />);
    expect(screen.getByText(/До 2 друзей за раз|Up to 2 friends at a time/)).toBeTruthy();
    expect(screen.getByRole('button', { name: /Позвать друзей|Invite friends/ })).toBeTruthy();
  });

  it('keeps a phone too weak to host from inviting, and says why', () => {
    answer();
    render(<SoloBand state={withSolo({ limit: 0 })} instances={[instance]} />);
    expect(screen.getByText(/This phone can't run a world for friends/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: /Позвать друзей|Invite friends/ })).toBeNull();
  });

  it('shows no phone line on a computer', () => {
    answer();
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    expect(screen.queryByText(/за раз|at once/)).toBeNull();
  });
});
