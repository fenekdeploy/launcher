import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ChatRoom, FriendPerson, FriendsView } from '../../lib/contracts';
import { forgetFriendsView } from '../friends/useFriends';
import { ShareButton, type ShareTarget } from './ShareServer';

const ME = { id: '00000000-0000-4000-8000-000000000000', nick: 'Alex' };

function friend(n: number, nick: string, online = false): FriendPerson {
  return {
    id: `10000000-0000-4000-8000-00000000000${String(n)}`,
    nick,
    at: 0,
    online,
    playing: null,
  };
}

const KIRA = friend(1, 'Kira_Mine', true);
const TIM = friend(2, 'TimBuilds');
const GROUP: ChatRoom = {
  id: '20000000-0000-4000-8000-000000000001',
  kind: 'group',
  name: 'River build',
  owner: ME.id,
  members: [ME, { id: TIM.id, nick: TIM.nick }, { id: KIRA.id, nick: KIRA.nick }],
  last: null,
  unread: 0,
};

function view(overrides: Partial<FriendsView> = {}): FriendsView {
  return {
    signedIn: true,
    connected: true,
    me: ME,
    friends: [TIM, KIRA],
    incoming: [],
    outgoing: [],
    blocked: [],
    rooms: [GROUP],
    unread: 0,
    visible: true,
    sanction: null,
    problem: null,
    ...overrides,
  };
}

const TARGET: ShareTarget = {
  server: { kind: 'listing', id: '1042' },
  name: 'Sky Example',
  address: 'sky.example.org:25570',
  icon: null,
};

type Sent = { room: string; body: string }[];

function backend(state: FriendsView, failSend = false): Sent {
  const sent: Sent = [];
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    if (cmd === 'friends_state') return state;
    if (cmd === 'friends_open_direct') return `room-of-${String(a.id)}`;
    if (cmd === 'friends_send') {
      if (failSend) throw new Error('offline');
      sent.push({ room: String(a.room), body: String(a.body) });
      return { id: 1, room: a.room, sender: ME.id, body: a.body, created: 0 };
    }
    if (cmd === 'skins_heads') return {};
    return null;
  });
  return sent;
}

function open() {
  render(<ShareButton target={TARGET} />);
  fireEvent.click(screen.getByRole('button', { name: 'Invite friends' }));
  return screen.getByRole('dialog', { name: 'Invite to the server' });
}

afterEach(() => {
  cleanup();
  forgetFriendsView();
  Reflect.deleteProperty(navigator, 'clipboard');
});

describe('ShareButton', () => {
  it('lists friends online first, then groups, and sends the server by its number', async () => {
    const sent = backend(view());
    const dialog = open();
    expect(within(dialog).getByText('sky.example.org:25570')).toBeVisible();
    const list = await within(dialog).findByRole('list', { name: 'Friends and groups' });
    const names = within(list)
      .getAllByRole('listitem')
      .map((item) => item.querySelector('bdi')?.textContent);
    expect(names).toEqual(['Kira_Mine', 'TimBuilds', 'River build']);

    fireEvent.click(within(dialog).getByRole('button', { name: 'Invite Kira_Mine' }));
    expect(await within(dialog).findByText('Sent')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Invite River build' }));
    await waitFor(() => {
      expect(sent).toEqual([
        { room: `room-of-${KIRA.id}`, body: '🖥 server 1042' },
        { room: GROUP.id, body: '🖥 server 1042' },
      ]);
    });
    // Sent once: the row says so instead of offering it again.
    expect(within(dialog).queryByRole('button', { name: 'Invite Kira_Mine' })).toBeNull();
  });

  it('says when a message did not go, and tries again', async () => {
    backend(view(), true);
    const dialog = open();
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Invite TimBuilds' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Couldn’t send');
    expect(within(dialog).getByRole('button', { name: 'Invite TimBuilds' })).toHaveTextContent(
      'Try again',
    );
  });

  it('keeps the link for friends without the launcher, signed out too', async () => {
    backend(view({ signedIn: false, friends: [], rooms: [] }));
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const dialog = open();
    expect(
      await within(dialog).findByText('Sign in to your launcher account to invite friends.'),
    ).toBeVisible();
    expect(within(dialog).getByText('fenek.to/server/1042/')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Copy' }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('https://fenek.to/server/1042/');
    });
    expect(await within(dialog).findByText('Copied')).toBeVisible();
  });

  it('searches when there are many, and closes on Escape with the focus back', async () => {
    const many = ['Ann', 'Bob', 'Cid', 'Dan', 'Eve', 'Fay'].map((nick, n) => friend(n, nick));
    backend(view({ friends: many, rooms: [] }));
    const dialog = open();
    const find = await within(dialog).findByRole('searchbox', { name: 'Find a friend' });
    fireEvent.change(find, { target: { value: 'ev' } });
    expect(within(dialog).getAllByRole('listitem')).toHaveLength(1);
    fireEvent.change(find, { target: { value: 'zzz' } });
    expect(within(dialog).getByText('No one found.')).toBeVisible();
    fireEvent.keyDown(find, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'Invite friends' })).toHaveFocus();
  });
});
