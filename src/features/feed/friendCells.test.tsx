import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  AppSnapshot,
  ChatMessage,
  ChatRoom,
  FriendsView,
  WorldsPreview,
  WorldsRoom,
} from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { forgetFriendsView } from '../friends/useFriends';
import { asked } from '../worlds/askedWorlds';
import { useFriendCells } from './friendCells';
import { forgetPutOff } from './laterInvites';
import { forgetPlaying } from './playing';
import { onShowChat } from '../friends/showChat';

const ME = { id: '00000000-0000-4000-8000-000000000001', nick: 'Me_Player' };
const ALEX = { id: '00000000-0000-4000-8000-000000000002', nick: 'Alex' };
const NOTCH = { id: '00000000-0000-4000-8000-000000000003', nick: 'Notch_1' };
const STEVE = { id: '00000000-0000-4000-8000-000000000004', nick: 'Steve' };
const CHAT = '10000000-0000-4000-8000-000000000001';
const CODE = 'AbCdEfGhIjKlMnOpQrStUv';
const now = () => Math.floor(Date.now() / 1000);

function message(id: number, sender: string, body: string, created = now() - 60): ChatMessage {
  return { id, room: CHAT, sender, body, created };
}

function chat(last: ChatMessage | null): ChatRoom {
  return {
    id: CHAT,
    kind: 'direct',
    name: '',
    owner: ME.id,
    members: [ME, ALEX],
    last,
    unread: 1,
  };
}

function signedIn(overrides: Partial<FriendsView> = {}): FriendsView {
  return {
    signedIn: true,
    connected: true,
    me: ME,
    friends: [],
    incoming: [],
    outgoing: [],
    blocked: [],
    rooms: [],
    unread: 0,
    visible: true,
    sanction: null,
    problem: null,
    ...overrides,
  };
}

const room: WorldsRoom = {
  id: '20000000-0000-4000-8000-000000000001',
  name: 'Island',
  description: '',
  minecraft: '1.21.1',
  revision: 1,
  owner: NOTCH.id,
  ownerNick: NOTCH.nick,
  role: 'member',
  world: null,
  members: 8,
  hosting: true,
  online: 2,
  maxPlayers: 8,
  created: 1,
  updated: 1,
  pack: null,
  mods: null,
};

const preview: WorldsPreview = {
  room: '20000000-0000-4000-8000-000000000009',
  name: 'Our base',
  ownerNick: ALEX.nick,
  members: 3,
  minecraft: '1.21.4',
  mods: 8,
  hosting: true,
};

function backend(view: FriendsView | null, rooms: WorldsRoom[] = []) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args });
    switch (cmd) {
      case 'friends_state':
        return view;
      case 'worlds_rooms':
        return rooms;
      case 'worlds_preview':
        return preview;
      case 'worlds_redeem':
        return { ...room, id: preview.room };
      case 'friends_open_direct':
        return CHAT;
      case 'friends_send':
        return message(9, ME.id, String(args.body));
      default:
        return null;
    }
  });
  return calls;
}

function Harness({
  snapshot,
  ...actions
}: Parameters<typeof useFriendCells>[2] & {
  snapshot: AppSnapshot;
}) {
  const { pinned, cells } = useFriendCells(snapshot, 0, actions);
  return (
    <div role="list">
      {pinned}
      {cells}
    </div>
  );
}

function show(snapshot: AppSnapshot = snapshotFixture()) {
  const onOpenWorld = vi.fn();
  const onOpenAccounts = vi.fn();
  render(<Harness snapshot={snapshot} onOpenWorld={onOpenWorld} onOpenAccounts={onOpenAccounts} />);
  return { onOpenWorld, onOpenAccounts };
}

function feedOff(changes: Partial<AppSnapshot['settings']['feed']>): AppSnapshot {
  const snapshot = snapshotFixture();
  return {
    ...snapshot,
    settings: { ...snapshot.settings, feed: { ...snapshot.settings.feed, ...changes } },
  };
}

describe('friends cards in the feed', () => {
  afterEach(() => {
    forgetFriendsView();
    forgetPutOff();
    forgetPlaying();
    asked.clear();
  });

  it('pins an invite first, with the world it leads to; Join takes it and opens the room', async () => {
    const calls = backend(signedIn({ rooms: [chat(message(5, ALEX.id, `🌍 world ${CODE}`))] }), []);
    const { onOpenWorld } = show();
    const card = (
      await screen.findByRole('heading', { name: /Alex.* invited you to a world/ })
    ).closest('article');
    expect(card).not.toBeNull();
    // The code itself is never on the card.
    expect(card).not.toHaveTextContent(CODE);
    await waitFor(() => {
      expect(card).toHaveTextContent(/Our base.*1\.21\.4.*8 mods/);
    });
    fireEvent.click(within(card as HTMLElement).getByRole('button', { name: 'Join' }));
    await waitFor(() => {
      expect(onOpenWorld).toHaveBeenCalledWith(preview.room);
    });
    expect(calls.find((c) => c.cmd === 'worlds_redeem')?.args).toEqual({ code: CODE });
    expect(screen.queryByRole('heading', { name: /invites you/ })).toBeNull();
  });

  it('Later puts an invite off for good; mine, old ones and other messages are none', async () => {
    backend(signedIn({ rooms: [chat(message(5, ALEX.id, `🌍 world ${CODE}`))] }));
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Later' }));
    expect(screen.queryByRole('heading', { name: /invites you/ })).toBeNull();

    // Shown again (another feed): still put off.
    forgetFriendsView();
    const { unmount } = render(
      <Harness snapshot={snapshotFixture()} onOpenWorld={vi.fn()} onOpenAccounts={vi.fn()} />,
    );
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole('heading', { name: /invites you/ })).toBeNull();
    unmount();

    for (const last of [
      message(6, ME.id, `🌍 world ${CODE}`),
      message(7, ALEX.id, `🌍 world ${CODE}`, now() - 25 * 3600),
      message(8, ALEX.id, `🌍 world short`),
      message(9, ALEX.id, 'hello'),
    ]) {
      forgetFriendsView();
      backend(signedIn({ rooms: [chat(last)] }));
      const view = show();
      await act(async () => {
        await Promise.resolve();
      });
      expect(screen.queryByRole('heading', { name: /invites you/ })).toBeNull();
      expect(view.onOpenWorld).not.toHaveBeenCalled();
      document.body.innerHTML = '';
    }
  });

  it('a world someone opened, a friend in another world, and a request', async () => {
    const calls = backend(
      signedIn({
        friends: [
          { ...NOTCH, at: 1, online: true, playing: '🌍 Island' },
          { ...STEVE, at: 1, online: true, playing: '🌍 Far land\n' },
          { ...ME, id: 'junk', at: 1, online: true, playing: '🌍 gnp‮.exe' },
          { ...ALEX, at: 1, online: false, playing: '🌍 Hidden' },
        ],
        incoming: [
          { id: 'req-1', nick: 'Builder_9', at: now() - 300, online: false, playing: null },
        ],
      }),
      [room],
    );
    const { onOpenWorld } = show();

    // Notch hosts a world of the player's rooms: Join, and no second card for Notch.
    const open = (await screen.findByRole('heading', { name: /.*Island.* is open/ })).closest(
      'article',
    ) as HTMLElement;
    expect(open).toHaveTextContent(/Host: .*Notch_1.* · .*2.*\/.*8.* playing/);
    fireEvent.click(within(open).getByRole('button', { name: 'Join' }));
    expect(onOpenWorld).toHaveBeenCalledWith(room.id);
    expect(screen.queryByRole('heading', { name: /Notch_1.* is in the world/ })).toBeNull();

    // Steve is in a world the player is not in. A world name with a direction mark is
    // none a room can have: no card. Alex hides being online: no card.
    expect(
      screen.getByRole('heading', { name: /Steve.* is in the world .*Far land/ }),
    ).toBeVisible();
    expect(screen.queryByRole('heading', { name: /gnp/ })).toBeNull();
    expect(screen.queryByRole('heading', { name: /Alex/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Ask for an invite' }));
    expect(await screen.findByText('Request sent')).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'friends_send')?.args).toEqual({
      room: CHAT,
      body: '🙋 world Far land',
    });

    const request = screen
      .getByRole('heading', { name: /Builder_9.* sent you a friend request/ })
      .closest('article') as HTMLElement;
    fireEvent.click(within(request).getByRole('button', { name: 'Accept' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_act')?.args).toEqual({
        action: 'accept',
        id: 'req-1',
      });
    });
  });

  it('three friends cards first; more friends in a game fold into one, requests wait', async () => {
    const players = ['Ann_1', 'Ben_2', 'Cat_3', 'Dan_4', 'Eve_5'].map((nick, n) => ({
      id: `p${String(n)}`,
      nick,
      at: 1,
      online: true,
      playing: 'Minecraft 1.21.1',
    }));
    const requests = ['Req_1', 'Req_2'].map((nick, n) => ({
      id: `r${String(n)}`,
      nick,
      at: n,
      online: false,
      playing: null,
    }));
    const calls = backend(signedIn({ friends: players, incoming: requests }), [room]);
    function Counted() {
      const cells = useFriendCells(snapshotFixture(), 0, {
        onOpenWorld: vi.fn(),
        onOpenAccounts: vi.fn(),
      });
      return (
        <div role="list" data-later={cells.later.length} data-all={cells.all.length}>
          {cells.pinned}
          {cells.cells}
        </div>
      );
    }
    render(<Counted />);
    // The open world and the two requests come first; the five games fold.
    expect(await screen.findByRole('heading', { name: /Island/ })).toBeVisible();
    expect(screen.getAllByRole('heading', { name: /sent you a friend request/ })).toHaveLength(2);
    expect(screen.queryByRole('heading', { name: /is playing/ })).toBeNull();
    const more = screen.getByRole('heading', { name: '5 more friends are playing' });
    const card = more.closest('article') as HTMLElement;
    expect(card).toHaveTextContent(/Ann_1.*Ben_2.*Cat_3.*Dan_4.*Eve_5/);
    const list = screen.getByRole('list');
    expect(list).toHaveAttribute('data-later', '0');
    // For you has every one: the world, two requests, five games.
    expect(list).toHaveAttribute('data-all', '8');
    expect(calls.some((c) => c.cmd === 'worlds_rooms')).toBe(true);
  });

  it('a friend playing: what, and a message in the friends sheet', async () => {
    const calls = backend(
      signedIn({
        friends: [{ ...ALEX, at: 1, online: true, playing: 'Minecraft 1.21.1 · Fabric' }],
      }),
    );
    const opened: string[] = [];
    const stop = onShowChat((chat) => opened.push(chat));
    show();
    const card = (
      await screen.findByRole('heading', {
        name: /Alex.* is playing .*Minecraft 1\.21\.1 · Fabric/,
      })
    ).closest('article') as HTMLElement;
    expect(card).toHaveTextContent('Playing now');
    fireEvent.click(within(card).getByRole('button', { name: 'Message' }));
    await waitFor(() => {
      expect(opened).toEqual([CHAT]);
    });
    expect(calls.find((c) => c.cmd === 'friends_open_direct')?.args).toEqual({ id: ALEX.id });
    stop();
  });

  it('signed out: a card to sign in until it is closed', async () => {
    const calls = backend(signedIn({ signedIn: false, me: null }));
    const { onOpenAccounts } = show();
    fireEvent.click(await screen.findByRole('button', { name: 'Sign in' }));
    expect(onOpenAccounts).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: "Don't show" }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { feed: { friendsSignIn: false } } },
      });
    });
    expect(calls.some((c) => c.cmd === 'worlds_rooms')).toBe(false);

    document.body.innerHTML = '';
    forgetFriendsView();
    show(feedOff({ friendsSignIn: false }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole('button', { name: 'Sign in' })).toBeNull();
  });

  it('off in the settings: no cards and no rooms asked; the menu turns them off', async () => {
    const calls = backend(
      signedIn({ incoming: [{ id: 'r', nick: 'Builder_9', at: 1, online: false, playing: null }] }),
    );
    show();
    fireEvent.click(await screen.findByRole('button', { name: /More: .*Builder_9/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide friends in the feed' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { feed: { friends: false } } },
      });
    });

    document.body.innerHTML = '';
    forgetFriendsView();
    const off = backend(
      signedIn({ incoming: [{ id: 'r', nick: 'Builder_9', at: 1, online: false, playing: null }] }),
    );
    show(feedOff({ friends: false }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole('heading')).toBeNull();
    expect(off.some((c) => c.cmd === 'worlds_rooms')).toBe(false);
  });
});
