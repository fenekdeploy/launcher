import { afterEach, describe, expect, it } from 'vitest';
import type { FriendsView } from '../../lib/contracts';
import { forgetPlaying, forgetStopped, markShown, notePlaying, playingNow } from './playing';

const T0 = 1_790_000_000_000;

function view(friends: FriendsView['friends']): FriendsView {
  return {
    signedIn: true,
    connected: true,
    me: { id: 'me', nick: 'Me_Player' },
    friends,
    incoming: [],
    outgoing: [],
    blocked: [],
    rooms: [],
    unread: 0,
    visible: true,
    sanction: null,
    problem: null,
  };
}

const alex = (playing: string | null, online = true) => ({
  id: 'a',
  nick: 'Alex',
  at: 1,
  online,
  playing,
});

describe('friends in a game', () => {
  afterEach(() => {
    forgetPlaying();
  });

  it('a game on at the first look shows at once, without minutes', () => {
    notePlaying(view([alex('Minecraft 1.21.1 · Fabric')]), true, T0);
    expect(playingNow(T0)).toEqual([
      { id: 'a', nick: 'Alex', game: 'Minecraft 1.21.1 · Fabric', minutes: null, stopped: false },
    ]);
  });

  it('a game that starts later shows after two minutes, with how long', () => {
    notePlaying(view([]), true, T0);
    notePlaying(view([alex('Minecraft 1.21.1')]), false, T0);
    expect(playingNow(T0 + 119_000)).toEqual([]);
    expect(playingNow(T0 + 3 * 60_000)).toMatchObject([{ id: 'a', minutes: 3 }]);
    // Another game starts the count again.
    notePlaying(view([alex('Minecraft 1.20.1')]), false, T0 + 4 * 60_000);
    expect(playingNow(T0 + 5 * 60_000)).toEqual([]);
  });

  it('worlds, offline friends and hidden ones are not games', () => {
    notePlaying(
      view([alex('🌍 Our base'), { ...alex('Minecraft 1.21.1', false), id: 'b', nick: 'Bo' }]),
      true,
      T0,
    );
    expect(playingNow(T0)).toEqual([]);
  });

  it('a shown card greys when the game stops, until a fresh look', () => {
    notePlaying(view([alex('Minecraft 1.21.1')]), true, T0);
    markShown(['a']);
    notePlaying(view([alex(null)]), false, T0 + 60_000);
    expect(playingNow(T0 + 60_000)).toMatchObject([{ id: 'a', stopped: true }]);
    forgetStopped();
    expect(playingNow(T0 + 60_000)).toEqual([]);

    // Not shown: it just goes.
    notePlaying(view([alex('Minecraft 1.21.1')]), true, T0);
    notePlaying(view([alex(null)]), false, T0 + 60_000);
    expect(playingNow(T0 + 60_000)).toEqual([]);
  });
});
