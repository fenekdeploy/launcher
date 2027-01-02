import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { WorldsMissingMod, WorldsSolo, WorldsState } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { onShowFriends } from '../friends/showChat';
import { forgetFriendsView } from '../friends/useFriends';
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
      missingMods: [],
      limit: 8,
      ...solo,
    },
  };
}

function missing(state: WorldsMissingMod['state'], ...names: string[]): WorldsMissingMod[] {
  return names.map((name) => ({ name, state, passed: false }));
}

type Call = { cmd: string; args: Record<string, unknown> };

/** Who is in the opened world's room, and why the service refuses an invite. */
interface Room {
  members?: unknown[];
  refused?: string;
}

function answer(rooms: unknown[] = [], { members = [], refused }: Room = {}): Call[] {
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
            rooms,
            unread: 0,
            visible: true,
            sanction: null,
            problem: null,
          };
        case 'worlds_solo_open':
          return ROOM;
        case 'worlds_room':
          return { room: {}, members };
        case 'worlds_invite':
          if (refused !== undefined)
            throw Object.assign(new Error('The worlds service said no.'), {
              code: 'INVALID_INPUT',
              retryable: false,
              diagnosticId: 'd-1',
              safeDetails: { worldsProblem: refused },
            });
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

afterEach(() => {
  cleanup();
  forgetFriendsView();
});

describe('SoloBand', () => {
  it('opens the world only when a friend is invited, with a one-time code', async () => {
    const calls = answer();
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    expect(screen.getByText('You’re in “⁨My island⁩”')).toBeInTheDocument();
    expect(screen.getByText('Single player · Minecraft 1.21.4')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
    expect(
      await screen.findByRole('dialog', { name: 'Invite friends to your world' }),
    ).toBeInTheDocument();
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

  it('calls a friend who is in the room already without another invite', async () => {
    const member = (state: string) => [
      { account: FRIEND, nick: 'Guest_One', role: 'member', state, joined: 1 },
    ];
    const calls = answer([], { members: member('active') });
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Invite Guest_One' }));
    await waitFor(() => {
      expect(called(calls, 'friends_send')[0]?.args).toEqual({
        room: 'chat-1',
        body: `🌍 room ${ROOM}`,
      });
    });
    expect(called(calls, 'worlds_invite')).toHaveLength(0);
    cleanup();

    // One who left needs a code again.
    const again = answer([], { members: member('left') });
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Invite Guest_One' }));
    await waitFor(() => {
      expect(called(again, 'worlds_invite')).toHaveLength(1);
    });
  });

  it('says why an invite was not made', async () => {
    const calls = answer([], { refused: 'limit' });
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Invite Guest_One' }));
    expect(
      await screen.findByText(/^There are already 20 open invites to this world/),
    ).toBeInTheDocument();
    expect(called(calls, 'friends_send')).toHaveLength(0);
  });

  it('makes a group’s invite for everyone in it', async () => {
    const someone = (id: string, nick: string) => ({ id, nick });
    const calls = answer([
      {
        id: 'group-1',
        kind: 'group',
        name: 'Builders',
        owner: ME,
        members: [
          someone(ME, 'Host_Player'),
          someone(FRIEND, 'Guest_One'),
          someone('33333333-3333-4333-8333-333333333333', 'Guest_Two'),
          someone('44444444-4444-4444-8444-444444444444', 'Guest_Three'),
        ],
        last: null,
        unread: 0,
      },
    ]);
    render(<SoloBand state={withSolo({})} instances={[instance]} />);
    fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Invite Builders' }));
    await waitFor(() => {
      expect(called(calls, 'friends_send')[0]?.args).toEqual({
        room: 'group-1',
        body: '🌍 world abcdefghijklmnopqrstuv',
      });
    });
    expect(called(calls, 'worlds_invite')[0]?.args).toEqual({ room: ROOM, hours: 24, uses: 3 });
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
    fireEvent.click(screen.getByRole('button', { name: 'Stop sharing' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_solo_close')).toHaveLength(1);
    });
  });

  it.each([
    ['it is off', { launcherSkins: false }],
    ['the launcher left it out after its crash', { launcherSkins: true, skinsAway: true }],
  ])('offers only to turn the launcher mod on when %s', async (_why, skins) => {
    const calls = answer();
    const off = { ...instance, ...skins };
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

  it('names the mods the catalog did not find and allows opening anyway', async () => {
    const calls = answer();
    render(
      <SoloBand
        state={withSolo({
          missingMods: missing('not_found', 'BelowLand-1.20.1-2.3.jar', 'shaderfix-fabric.jar'),
        })}
        instances={[instance]}
      />,
    );
    const band = screen.getByRole('region', { name: 'We couldn’t find 2 mods' });
    expect(band).toHaveTextContent('\u2068BelowLand\u2069, \u2068shaderfix\u2069');
    expect(band).toHaveTextContent('so they won’t have to install anything.');
    expect(screen.queryByRole('button', { name: 'Invite friends' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Show files' }));
    await waitFor(() => {
      const request = called(calls, 'open_instance_folder')[0]?.args.request as {
        payload: Record<string, unknown>;
      };
      expect(request.payload).toEqual({ instanceId: instance.id, folder: 'mods' });
    });
    // One press sends them to friends with the world.
    fireEvent.click(screen.getByRole('button', { name: 'Send the mods' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_pass_mods')[0]?.args).toEqual({ id: null });
    });
    // Opening anyway sends manualMods: true to worlds_solo_open.
    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Open anyway' }));
    expect(
      await screen.findByRole('dialog', { name: 'Invite friends to your world' }),
    ).toBeInTheDocument();
    // A window that opened by itself takes no press for its first moment.
    const inviteOne = await screen.findByRole('button', { name: 'Invite Guest_One' });
    await waitFor(
      () => {
        fireEvent.click(inviteOne);
        expect(called(calls, 'worlds_solo_open')[0]?.args).toEqual({ manualMods: true });
      },
      { timeout: 3000 },
    );
  });

  it('offers a mod once: refused ones are to remove, the rest friends install', () => {
    answer();
    const one = { name: 'home-1.0.jar', passed: true };
    const { rerender } = render(
      <SoloBand
        state={withSolo({ missingMods: [{ ...one, state: 'checking' }] })}
        instances={[instance]}
      />,
    );
    expect(screen.getByText('Checking \u2068home\u2069')).toBeInTheDocument();
    rerender(
      <SoloBand
        state={withSolo({ missingMods: [{ ...one, state: 'refused' }] })}
        instances={[instance]}
      />,
    );
    const refused = screen.getByRole('region', { name: '\u2068home\u2069 didn’t pass our check' });
    expect(refused).toHaveTextContent('Remove it to invite friends.');
    within(refused).getByRole('button', { name: 'Show files' });
    rerender(
      <SoloBand
        state={withSolo({ missingMods: [{ ...one, state: 'not_found' }] })}
        instances={[instance]}
      />,
    );
    const lost = screen.getByRole('region', { name: 'We couldn’t find \u2068home\u2069' });
    expect(lost).toHaveTextContent('Friends will have to install it themselves.');
    within(lost).getByRole('button', { name: 'Open anyway' });
    expect(screen.queryByRole('button', { name: 'Send the mod' })).toBeNull();
  });

  it('counts the mods that came while the rest are looked for, and lists them all', () => {
    answer();
    const names = Array.from({ length: 14 }, (_, i) => `Mod${String.fromCharCode(65 + i)}-1.0.jar`);
    const mods = [
      ...missing('ready', ...names.slice(0, 3)),
      ...missing('checking', ...names.slice(3, 9)),
      ...missing('searching', ...names.slice(9)),
    ];
    render(<SoloBand state={withSolo({ missingMods: mods })} instances={[instance]} />);
    const band = screen.getByRole('region', { name: 'Looking for mods: 3 of 14 ready' });
    expect(within(band).getByRole('progressbar')).toHaveAttribute('value', '3');
    fireEvent.click(within(band).getByRole('button', { name: 'and 11 more' }));
    const list = within(screen.getByRole('dialog', { name: 'Mods outside the catalog: 14' }));
    expect(list.getAllByRole('listitem')).toHaveLength(14);
    expect(list.getAllByText('Ready')).toHaveLength(3);
    expect(list.getAllByText('Checking')).toHaveLength(6);
    expect(list.getAllByText('Looking')).toHaveLength(5);
  });

  it('waits for one mod, opens anyway from the menu, and invites once it is there', async () => {
    answer();
    const { rerender } = render(
      <SoloBand
        state={withSolo({ missingMods: missing('searching', 'BelowLand-2.3.jar') })}
        instances={[instance]}
      />,
    );
    expect(screen.getByText('Looking for \u2068BelowLand\u2069')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open anyway' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Open anyway' }));
    expect(
      await screen.findByRole('dialog', { name: 'Invite friends to your world' }),
    ).toBeInTheDocument();
    rerender(
      <SoloBand
        state={withSolo({ missingMods: missing('ready', 'BelowLand-2.3.jar') })}
        instances={[instance]}
      />,
    );
    expect(screen.getByRole('button', { name: 'Invite friends' })).toBeInTheDocument();
  });

  it('hard-blocks harmful mods without an Open anyway option', () => {
    answer();
    render(
      <SoloBand
        state={withSolo({
          harmfulMods: ['bad-mod-1.0.jar'],
          missingMods: missing('not_found', 'other.jar'),
        })}
        instances={[instance]}
      />,
    );
    const band = screen.getByRole('region', { name: '\u2068bad-mod\u2069 is dangerous' });
    // The file to remove, by its whole name.
    expect(band).toHaveTextContent('bad-mod-1.0.jar');
    expect(screen.queryByRole('button', { name: 'Open anyway' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Invite friends' })).toBeNull();
  });

  it('keeps an open world open even if its mods are named', () => {
    answer();
    render(
      <SoloBand
        state={withSolo({
          missingMods: missing('not_found', 'x.jar'),
          open: { room: ROOM, folder: 'New World', players: [], backupAt: null },
        })}
        instances={[instance]}
      />,
    );
    expect(screen.getByRole('button', { name: 'Stop sharing' })).toBeInTheDocument();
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
    fireEvent.click(screen.getByRole('button', { name: /You’re in/ }));
    expect(screen.getByText(/Up to 2 friends at a time/)).toBeTruthy();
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

  it('opens its window once when the game asked for it', async () => {
    const calls = answer();
    const { rerender } = render(
      <SoloBand state={withSolo({ world: null })} instances={[instance]} inviteAsked />,
    );
    // The world is not known yet: the window waits for it.
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(<SoloBand state={withSolo({})} instances={[instance]} inviteAsked />);
    expect(await screen.findByRole('dialog')).toBeTruthy();
    // The launcher comes to the front: a resize then only moves it.
    fireEvent(window, new Event('resize'));
    expect(screen.getByRole('dialog')).toBeTruthy();
    expect(called(calls, 'worlds_solo_open')).toHaveLength(0);
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(
      <SoloBand
        state={withSolo({ open: { room: ROOM, folder: 'New World', players: [], backupAt: null } })}
        instances={[instance]}
        inviteAsked
      />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('sends nothing for a press meant for the game', async () => {
    const calls = answer();
    let now = 50_000;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => now);
    render(<SoloBand state={withSolo({})} instances={[instance]} inviteAsked />);
    const invite = await screen.findByRole('button', { name: 'Invite Guest_One' });
    // Space or Enter held for the game presses the window itself, which does nothing.
    expect(screen.getByRole('dialog')).toHaveFocus();
    fireEvent.click(invite);
    now += 999;
    fireEvent.click(invite);
    // The player went back to the game, and the launcher comes to the front again.
    now += 5_000;
    fireEvent(window, new Event('focus'));
    fireEvent.click(invite);
    expect(invite).toBeEnabled();
    expect(called(calls, 'friends_open_direct')).toHaveLength(0);
    expect(called(calls, 'worlds_solo_open')).toHaveLength(0);
    now += 1_000;
    fireEvent.click(invite);
    await waitFor(() => {
      expect(called(calls, 'friends_send')).toHaveLength(1);
    });
    clock.mockRestore();
  });

  it('leads on when nobody can be invited yet', async () => {
    const view = {
      signedIn: false,
      connected: false,
      me: null,
      friends: [],
      incoming: [],
      outgoing: [],
      blocked: [],
      rooms: [],
      unread: 0,
      visible: true,
      sanction: null,
      problem: null,
    };
    const opened: unknown[] = [];
    const show = (signedIn: boolean) => {
      mockIPC(
        (cmd, args) => {
          if (cmd === 'friends_state') return { ...view, signedIn };
          if (cmd === 'launcher_account_open') opened.push(args);
          return cmd === 'plugin:event|listen' ? 1 : null;
        },
        { shouldMockEvents: true },
      );
      render(<SoloBand state={withSolo({})} instances={[instance]} inviteAsked />);
    };
    show(false);
    fireEvent.click(await screen.findByRole('button', { name: /^(Войти|Sign in)$/ }));
    await waitFor(() => {
      expect(opened).toHaveLength(1);
    });
    cleanup();
    forgetFriendsView();
    let friends = 0;
    const stop = onShowFriends(() => {
      friends += 1;
    });
    show(true);
    fireEvent.click(await screen.findByRole('button', { name: /^(Добавить друга|Add a friend)$/ }));
    stop();
    expect(friends).toBe(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
