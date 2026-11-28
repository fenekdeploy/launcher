import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { SharedQuests, WorldQuests, WorldsMember, WorldsRoom } from '../../lib/contracts';
import { RoomQuests } from './RoomQuests';

const ROOM = '4f0b2c3e-5a1d-4c7e-9f00-1234567890ab';
const WORLD = '6a7e5d3c-2b1a-4f01-8e00-0000000000aa';

const room = (extra: Partial<WorldsRoom> = {}) =>
  ({
    id: ROOM,
    name: 'Island',
    description: '',
    minecraft: '1.21.1',
    revision: 1,
    owner: 'kira',
    ownerNick: 'Kira',
    role: 'owner',
    world: WORLD,
    members: 3,
    hosting: false,
    online: 0,
    maxPlayers: 8,
    created: 1,
    updated: 1,
    pack: null,
    mods: 3,
    lastPack: null,
    ...extra,
  }) as WorldsRoom;

const member = (account: string, nick: string, state = 'active'): WorldsMember => ({
  account,
  nick,
  role: account === 'kira' ? 'owner' : 'member',
  state,
  joined: 1,
  playing: false,
});

const MEMBERS = [member('kira', 'Kira'), member('tim', 'Tim'), member('old', 'Gone', 'left')];

const book = (done: number): WorldQuests => ({
  done,
  total: 6,
  played: done > 0,
  icons: {},
  look: null,
  pictures: {},
  next: [],
  chapters: [
    {
      id: 'A',
      title: 'Welcome',
      icon: null,
      done,
      total: 6,
      quests: [],
      images: [],
    },
  ],
});

const answer = (chosen: string): SharedQuests => ({
  players: [
    { nick: 'Kira', done: 2, team: 't1', shown: chosen === 'Kira' },
    { nick: 'Tim', done: null, team: null, shown: chosen === 'Tim' },
  ],
  quests: book(chosen === 'Kira' ? 2 : 0),
});

describe('RoomQuests', () => {
  it("shows the owner's progress and each member's count, and another member's when chosen", async () => {
    const asked: Record<string, unknown>[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'worlds_room_quests') {
        const a = args as Record<string, unknown>;
        asked.push(a);
        return answer(a.chosen as string);
      }
      return null;
    });
    render(<RoomQuests room={room()} members={MEMBERS} me="kira" />);
    expect(await screen.findByRole('progressbar', { name: 'Quests done' })).toHaveAttribute(
      'value',
      '2',
    );
    expect(asked[0]).toEqual({
      of: { room: ROOM, world: WORLD, single: false },
      nicks: ['Kira', 'Tim'],
      chosen: 'Kira',
      language: 'en',
    });
    expect(
      screen.getByText(
        'The modpack’s quest book and progress from the room’s world on this computer',
      ),
    ).toBeInTheDocument();
    const whose = screen.getByRole('combobox', { name: 'Whose progress' });
    fireEvent.click(whose);
    fireEvent.click(screen.getByRole('option', { name: "Tim, hasn't started yet" }));
    await waitFor(() => {
      expect(screen.getByRole('progressbar', { name: 'Quests done' })).toHaveAttribute(
        'value',
        '0',
      );
    });
    expect(asked.at(-1)?.chosen).toBe('Tim');
  });

  it('asks a single-player room by its kind, and shows nothing without a book', async () => {
    const asked: string[] = [];
    let of: unknown = null;
    mockIPC((cmd, args) => {
      asked.push(cmd);
      if (cmd === 'worlds_room_quests') of = (args as Record<string, unknown>).of;
      return null;
    });
    const { container } = render(
      <RoomQuests room={room({ kind: 'single' })} members={MEMBERS} me="kira" />,
    );
    // Not on this computer: what the host sent, of which there is none.
    await waitFor(() => {
      expect(asked).toEqual(['worlds_room_quests', 'worlds_room_quests_kept']);
    });
    expect(of).toEqual({ room: ROOM, world: WORLD, single: true });
    expect(container).toBeEmptyDOMElement();
  });

  it('shows a member what the host last sent, and when', async () => {
    const asked: Record<string, unknown>[] = [];
    mockIPC((cmd, args) => {
      if (cmd === 'worlds_room_quests') throw new Error('a member has no world here');
      if (cmd === 'worlds_room_quests_kept') {
        asked.push(args as Record<string, unknown>);
        return { ...answer('Tim'), updated: Math.floor(Date.now() / 1000) - 300 };
      }
      return null;
    });
    render(<RoomQuests room={room({ role: 'member', world: null })} members={MEMBERS} me="tim" />);
    expect(await screen.findByRole('progressbar', { name: 'Quests done' })).toHaveAttribute(
      'value',
      '0',
    );
    expect(asked[0]).toEqual({
      room: ROOM,
      members: ['Kira', 'Tim'],
      chosen: 'Tim',
      minecraft: '1.21.1',
      language: 'en',
    });
    expect(
      screen.getByText(
        'The modpack’s quest book and progress, as last sent by the room’s host, updated 5 minutes ago',
      ),
    ).toBeInTheDocument();
  });

  it('shows who else did a quest, in the whole book', async () => {
    const quest = (id: string, title: string, state: 'done' | 'open') => ({
      id,
      title,
      description: null,
      icon: null,
      state,
      started: false,
      tasks: null,
      after: null,
      dependencies: [],
      x: 0,
      y: Number(id),
      size: 1,
      shape: 'circle',
      optional: false,
    });
    const withQuests: WorldQuests = {
      ...book(1),
      chapters: [
        {
          id: 'A',
          title: 'Welcome',
          icon: null,
          done: 1,
          total: 2,
          quests: [quest('1', 'Wood', 'done'), quest('2', 'Stone', 'open')],
          images: [],
        },
      ],
    };
    mockIPC((cmd) => {
      if (cmd === 'worlds_room_quests') {
        return {
          ...answer('Kira'),
          quests: withQuests,
          doneBy: { '1': ['Kira', 'Tim'], '2': ['Tim'] },
        };
      }
      return null;
    });
    render(<RoomQuests room={room()} members={MEMBERS} me="kira" />);
    fireEvent.click(await screen.findByRole('button', { name: 'All quests' }));
    // The shown player's own progress is the book; the others are named.
    const all = within(await screen.findByRole('dialog'));
    expect(await all.findAllByText('Done by Tim')).toHaveLength(2);
    expect(all.queryByText(/Kira/)).toBeNull();
  });
});
