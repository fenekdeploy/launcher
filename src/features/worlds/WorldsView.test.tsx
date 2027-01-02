import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import {
  type AppSnapshot,
  type InstanceSummary,
  type LocalWorld,
  type OperationResult,
  WORLDS_PROBLEMS,
  type WorldsHandoffStatus,
  type WorldsRoom,
  type WorldsState,
} from '../../lib/contracts';
import { appStore } from '../../lib/store';
import { strings } from '../../lib/strings';
import { accountFixture, instanceFixture, snapshotFixture } from '../../test/fixtures';
import { onShowChat } from '../friends/showChat';
import { asked as askedWorlds } from './askedWorlds';
import { forgetMaps } from './pictures';
import { WorldsView } from './WorldsView';

const ROOM = '6f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';
const OTHER = '7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';
const WORLD = '8f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';
const ME = '11111111-1111-4111-8111-111111111111';
const FRIEND = '22222222-2222-4222-8222-222222222222';

const mine: WorldsRoom = {
  id: ROOM,
  name: 'Our base',
  description: 'Built together',
  minecraft: '1.21.1',
  revision: 1,
  owner: ME,
  ownerNick: 'Host_Player',
  role: 'owner',
  world: WORLD,
  members: 2,
  hosting: false,
  online: 0,
  maxPlayers: 8,
  created: 1_760_000_000,
  updated: 1_760_000_000,
  pack: null,
  mods: null,
};

const theirs: WorldsRoom = {
  ...mine,
  id: OTHER,
  name: 'Friend world',
  owner: FRIEND,
  ownerNick: 'Guest_One',
  role: 'member',
  world: null,
  hosting: true,
  online: 1,
};

const local: LocalWorld = {
  id: WORLD,
  name: 'Our base',
  minecraft: '1.21.1',
  eulaAccepted: true,
  serverInstalled: false,
  settings: {
    seed: '',
    preset: 'normal',
    difficulty: 'normal',
    gameMode: 'survival',
    hardcore: false,
    pvp: true,
    maxPlayers: 8,
  },
  createdAt: '2026-10-19T00:00:00Z',
  lastRun: null,
  played: false,
  loader: null,
  mods: 0,
  generation: null,
  source: null,
  updatePending: false,
  sandboxSupport: 'full',
};

const idle: WorldsState = {
  preparing: null,
  hosting: null,
  guest: null,
  failed: null,
  maintenance: false,
};

/** A guest of `room` with the connection up. */
function guestIn(room: string): WorldsState {
  return {
    ...idle,
    guest: {
      room,
      connected: true,
      refused: null,
      path: 'direct',
      relayPlace: null,
      reconnecting: false,
      gaveUp: false,
    },
  };
}

const asked = {
  sha256: 'ab'.repeat(32),
  mods: 3,
  newMods: 2,
  names: ['fabric-api.jar', 'sodium.jar'],
  bytes: 2 * 1024 * 1024,
};

/** A LauncherError carrying a worlds.lapi.sh problem. */
function problem(name: string): Error {
  return Object.assign(new Error('Our worlds server refused the request.'), {
    code: 'INVALID_INPUT',
    retryable: false,
    diagnosticId: 'd-1',
    safeDetails: { worldsProblem: name },
  });
}

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

function setup(
  answers: Answers = {},
  signedIn = true,
  props: Omit<ComponentProps<typeof WorldsView>, 'snapshot'> = {},
  instances?: InstanceSummary[],
  snap: Partial<AppSnapshot> = {},
) {
  const calls: Call[] = [];
  mockIPC(
    (cmd, args) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      calls.push({ cmd, args: payload });
      const answer = answers[cmd];
      if (answer !== undefined) return answer(payload);
      switch (cmd) {
        case 'get_app_snapshot':
          return snapshotFixture();
        case 'worlds_state':
          return idle;
        case 'worlds_rooms':
          return [mine, theirs];
        case 'worlds_local':
          return [local];
        case 'worlds_versions':
          return [{ id: '1.21.1', name: null }];
        case 'worlds_mod_sources':
          return { fit: [], unfit: [] };
        case 'worlds_room':
          return {
            room: mine,
            members: [
              { account: ME, nick: 'Host_Player', role: 'owner', state: 'active', joined: 1 },
              { account: FRIEND, nick: 'Guest_One', role: 'member', state: 'active', joined: 2 },
            ],
          };
        case 'plugin:event|listen':
          return 1;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  const account = accountFixture(
    signedIn
      ? {
          launcherAccount: {
            id: ME,
            nick: 'Host_Player',
            emailVerified: true,
            signingIn: false,
            needsSignIn: false,
            problem: null,
            phoneOperationId: null,
          },
        }
      : {},
  );
  const view = (now: Partial<AppSnapshot>) => (
    <WorldsView
      snapshot={snapshotFixture({
        account,
        ...(instances !== undefined ? { instances } : {}),
        ...now,
      })}
      {...props}
    />
  );
  const { rerender } = render(view(snap));
  return {
    calls,
    /** The launcher's state moves on. */
    now: (next: Partial<AppSnapshot>) => {
      rerender(view(next));
    },
  };
}

type Call = { cmd: string; args: Record<string, unknown> };
const called = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd);

describe('WorldsView', () => {
  it('shows the two ways to play and signs in right there', async () => {
    const { calls } = setup({}, false);
    expect(
      screen.getByRole('heading', { name: 'Your own world with friends' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { name: 'What else you get with a launcher account' }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    await waitFor(() => {
      expect(called(calls, 'launcher_account_open')[0]?.args).toMatchObject({ screen: 'login' });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create account' }));
    await waitFor(() => {
      expect(called(calls, 'launcher_account_open')[1]?.args).toMatchObject({
        screen: 'register',
      });
    });
    expect(called(calls, 'worlds_rooms')).toHaveLength(0);
    // This service could not be asked: no empty place is kept for its servers.
    expect(called(calls, 'feed_server_ads')[0]?.args).toMatchObject({ place: 'worlds' });
    expect(screen.queryByRole('heading', { name: 'Online servers' })).toBeNull();
  });

  it('says that a room could not be opened, and opens it on "Try again"', async () => {
    let away = true;
    const gone = () => Promise.reject(problem('unavailable'));
    setup(
      {
        worlds_rooms: () => (away ? gone() : [mine]),
        worlds_room: () => (away ? gone() : { room: mine, members: [] }),
      },
      true,
      { initialRoom: ROOM },
    );
    expect(await screen.findByRole('heading', { name: "Couldn't open this world" })).toBeVisible();
    away = false;
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('heading', { name: 'Our base' })).toBeVisible();
  });

  it('shows no servers while they come and when there are none', async () => {
    let answer: (view: { ads: never[]; stale: boolean }) => void = () => undefined;
    setup(
      {
        feed_server_ads: () =>
          new Promise((resolve) => {
            answer = resolve;
          }),
      },
      false,
    );
    expect(screen.queryByRole('heading', { name: 'Online servers' })).toBeNull();
    await act(async () => {
      answer({ ads: [], stale: false });
      await Promise.resolve();
    });
    expect(screen.queryByRole('heading', { name: 'Online servers' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeInTheDocument();
  });

  it('shows the servers read before at once while it asks again', async () => {
    const ad = {
      id: '9',
      name: 'Northern Land',
      address: 'play.example.net',
      text: 'Survival with clans.',
      version: '26.3',
      versions: ['26.3'],
      icon: null,
      up: null,
      online: null,
      max: null,
      startsAt: null,
      endsAt: Math.floor(Date.now() / 1000) + 3600,
      weight: 10,
      erid: null,
      banner: null,
      licensed: null,
      tags: [],
    };
    setup({ feed_server_ads: () => ({ ads: [ad], stale: false }) }, false);
    expect(await screen.findByRole('article', { name: 'Ad: Northern Land' })).toBeInTheDocument();
    cleanup();
    // Worlds shown again: the tile is there before the service answers.
    setup({ feed_server_ads: () => new Promise(() => undefined) }, false);
    expect(screen.getByRole('article', { name: 'Ad: Northern Land' })).toBeInTheDocument();
  });

  it('lists rooms and opens the own world for friends', async () => {
    const { calls } = setup();
    const base = (await screen.findByText('Our base')).closest('li');
    expect(base).not.toBeNull();
    const card = within(base as HTMLElement);
    expect(card.getByText(/ · on this computer$/)).toBeInTheDocument();
    expect(card.getByText('Closed')).toBeInTheDocument();
    fireEvent.click(card.getByRole('button', { name: 'Open for friends' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_host')).toEqual([{ cmd: 'worlds_host', args: { room: ROOM } }]);
    });
    // A friend's open room can be joined.
    const friend = within(screen.getByText('Friend world').closest('li') as HTMLElement);
    expect(friend.getByText('Open · 1 of 8')).toBeInTheDocument();
    fireEvent.click(friend.getByRole('button', { name: 'Join' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_join')).toHaveLength(1);
    });
  });

  it('wakes the sleeping world of a friend on Join, and stops waiting on request', async () => {
    const waiting = { answer: (): void => undefined };
    const { calls } = setup({
      worlds_rooms: () => [mine, { ...theirs, hosting: false, online: 0, sleeping: true }],
      worlds_wake_join: () =>
        new Promise<void>((resolve) => {
          waiting.answer = resolve;
        }),
    });
    const friend = within((await screen.findByText('Friend world')).closest('li') as HTMLElement);
    expect(friend.getByText('Asleep')).toBeInTheDocument();
    fireEvent.click(friend.getByRole('button', { name: 'Join' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_wake_join')[0]?.args).toEqual({ room: OTHER });
    });
    expect(friend.getByRole('button', { name: 'Waking up the world…' })).toBeInTheDocument();
    fireEvent.click(friend.getByRole('button', { name: 'Stop waiting' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_wake_cancel')).toHaveLength(1);
    });
    waiting.answer();
    await waitFor(() => {
      expect(friend.queryByRole('button', { name: 'Stop waiting' })).toBeNull();
    });
  });

  it('plays the hosted world once its game is installed', async () => {
    let ready = false;
    const { calls } = setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'ready',
          players: ['Guest_One'],
          ended: null,
          reopening: false,
          clean: null,
        },
      }),
      worlds_instance: () => ({ instanceId: 'inst-1', ready, consent: null }),
      install_instance: () => ({ operationId: 'op-1', instanceId: 'inst-1' }),
    });
    // The band says it, with Play and Close; the room's row keeps only Open.
    expect(await screen.findByText('\u2068Our base\u2069 is open')).toBeInTheDocument();
    expect(screen.getByText('1 player: Guest_One')).toBeInTheDocument();
    const row = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    expect(row.getAllByRole('button').map((button) => button.textContent)).toEqual(['Details']);
    const card = within(screen.getByRole('region', { name: 'World state' }));
    expect(card.getByRole('button', { name: 'Play' })).toHaveAccessibleDescription(
      '\u2068Our base\u2069 is open',
    );
    fireEvent.click(card.getByRole('button', { name: 'Play' }));
    expect(await card.findByText(/being installed/)).toBeInTheDocument();
    expect(called(calls, 'install_instance')).toHaveLength(1);
    expect(called(calls, 'worlds_play')).toHaveLength(0);

    ready = true;
    fireEvent.click(card.getByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_play')).toHaveLength(1);
    });
    const request = called(calls, 'worlds_play')[0]?.args.request as { payload: unknown };
    expect(request.payload).toEqual({ room: ROOM });
    fireEvent.click(card.getByRole('button', { name: 'Close world' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_stop_hosting')).toHaveLength(1);
    });
  });

  it('installs the mods of a room for a guest only after asking', async () => {
    const sha256 = 'ab'.repeat(32);
    const modded: WorldsRoom = {
      ...theirs,
      pack: { version: '33333333-3333-4333-8333-333333333333', sha256 },
    };
    const { calls } = setup({
      worlds_rooms: () => [mine, modded],
      worlds_state: () => ({
        ...idle,
        guest: {
          room: OTHER,
          connected: true,
          refused: null,
          path: 'direct',
          relayPlace: null,
          reconnecting: false,
          gaveUp: false,
        },
      }),
      worlds_instance: (args) =>
        args.accept === sha256
          ? { instanceId: 'inst-2', ready: true, consent: null }
          : {
              instanceId: 'inst-2',
              ready: false,
              consent: {
                sha256,
                mods: 3,
                newMods: 2,
                names: ['fabric-api.jar', 'sodium.jar'],
                bytes: 2 * 1024 * 1024,
              },
            },
    });
    await screen.findByText('Friend world');
    const card = within(screen.getByRole('region', { name: 'World state' }));
    fireEvent.click(await card.findByRole('button', { name: 'Play' }));
    expect(await card.findByText('This room uses 3 mods')).toBeInTheDocument();
    expect(
      card.getByText(/2 mods are new to this computer \(2.0 MiB to download\)/),
    ).toBeInTheDocument();
    expect(card.getByText(/fabric-api\.jar, sodium\.jar/)).toBeInTheDocument();
    expect(card.getByText(/Mods are programs/)).toBeInTheDocument();
    expect(called(calls, 'worlds_instance')[0]?.args).toEqual({ room: OTHER, accept: null });
    expect(called(calls, 'worlds_play')).toHaveLength(0);

    // Not now: nothing more happens.
    fireEvent.click(card.getByRole('button', { name: 'Not now' }));
    expect(card.queryByText('This room uses 3 mods')).not.toBeInTheDocument();
    expect(called(calls, 'worlds_instance')).toHaveLength(1);

    fireEvent.click(card.getByRole('button', { name: 'Play' }));
    fireEvent.click(await card.findByRole('button', { name: 'Install mods' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_play')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_instance')[2]?.args).toEqual({ room: OTHER, accept: sha256 });
  });

  it('shows why a start failed and a refused login', async () => {
    setup({
      worlds_state: () => ({
        ...idle,
        failed: 'nick_unfit',
        guest: {
          room: OTHER,
          connected: false,
          refused: 'ROOM_FULL',
          path: 'relay',
          relayPlace: null,
          reconnecting: false,
          gaveUp: true,
        },
      }),
    });
    expect(await screen.findByText(/Your launcher nick can’t be/)).toBeInTheDocument();
    expect(screen.getByText('The world is full.')).toBeInTheDocument();
    expect(screen.getByText('Couldn’t join \u2068Friend world\u2069')).toBeInTheDocument();
    // A lost connection says nothing about its path.
    expect(screen.queryByText(/relay\.lapi\.sh, as no direct path/)).toBeNull();
  });

  it('shows the own open world with its live player count, the host included', async () => {
    setup({
      // The service has not seen the session yet.
      worlds_rooms: () => [mine],
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'ready',
          players: ['Host_Player', 'Guest_One'],
          ended: null,
          reopening: false,
          clean: null,
        },
      }),
    });
    expect(await screen.findByText('Open · 2 of 8')).toBeInTheDocument();
    expect(screen.queryByText('Closed')).toBeNull();
  });

  it('joins again after the connection to the host was lost', async () => {
    const { calls } = setup({
      worlds_state: () => ({
        ...idle,
        guest: {
          room: OTHER,
          connected: false,
          refused: null,
          path: null,
          reconnecting: false,
          gaveUp: false,
        },
      }),
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Reconnect' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_join')[0]?.args).toEqual({ room: OTHER });
    });
    expect(called(calls, 'worlds_disconnect')).toHaveLength(1);
  });

  it('says it connects again while the tunnel comes back', async () => {
    setup({
      worlds_state: () => ({
        ...idle,
        guest: {
          room: OTHER,
          connected: false,
          refused: null,
          path: null,
          reconnecting: true,
          gaveUp: false,
        },
      }),
    });
    expect(await screen.findByText('Connection lost. Reconnecting…')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Reconnect' })).toBeNull();
  });

  it('says whether the guest plays directly or through the relay', async () => {
    setup({
      worlds_state: () => ({
        ...idle,
        guest: {
          room: OTHER,
          connected: true,
          refused: null,
          path: 'relay',
          relayPlace: { code: 'ist', name: 'Istanbul', country: 'TR', lat: 41.01, lon: 28.98 },
          reconnecting: false,
          gaveUp: false,
        },
      }),
    });
    expect(await screen.findByText('Connected through a relay: Istanbul')).toBeInTheDocument();
  });

  it('says the room is opened again after a lapsed lease, with the world still running', async () => {
    setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'ready',
          players: ['Host_Player'],
          ended: 'session_lost',
          reopening: true,
          clean: null,
        },
      }),
    });
    expect(
      await screen.findByText('The connection dropped. Your friends will reconnect automatically.'),
    ).toBeInTheDocument();
    expect(screen.queryByText(/opened on another computer/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Close' })).toBeNull();
    expect(screen.getByText('\u2068Our base\u2069 is reopening')).toBeInTheDocument();
  });

  it('says the hosted world closed, and why, until it is put away', async () => {
    const { calls } = setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'exited',
          players: [],
          ended: 'server_exited',
          reopening: false,
          clean: false,
        },
      }),
    });
    const band = within(await screen.findByRole('region', { name: 'World state' }));
    expect(await band.findByText('\u2068Our base\u2069 is closed')).toBeInTheDocument();
    expect(band.getByText(/^The server stopped with an error\./)).toBeInTheDocument();
    expect(band.queryByRole('button', { name: 'Play' })).toBeNull();
    fireEvent.click(band.getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_stop_hosting')).toHaveLength(1);
    });
  });

  it('offers a way back after the server crashed too often', async () => {
    const at = Date.UTC(2026, 10, 16, 18, 20) / 1000;
    const { calls } = setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'exited',
          players: [],
          ended: 'gave_up',
          reopening: false,
          clean: true,
          rescue: {
            crashes: 3,
            mod: 'chunky',
            modServerOnly: true,
            backup: { id: 'b-1', at },
          },
        },
      }),
    });
    const band = within(await screen.findByRole('region', { name: 'World state' }));
    expect(await band.findByText(/crashed 3 times in an hour/)).toBeInTheDocument();
    fireEvent.click(band.getByRole('button', { name: /^Turn off/ }));
    await waitFor(() => {
      expect(called(calls, 'worlds_server_mod')[0]?.args).toEqual({
        world: WORLD,
        name: 'chunky',
        on: false,
      });
    });
    expect(await band.findByText(/turned off on the server/)).toBeInTheDocument();
    fireEvent.click(band.getByRole('button', { name: /^Restore backup/ }));
    fireEvent.click(await band.findByRole('button', { name: 'Restore' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_restore')[0]?.args).toEqual({ world: WORLD, backup: 'b-1' });
    });
    expect(await band.findByText(/The world has been/)).toBeInTheDocument();
    fireEvent.click(band.getByRole('button', { name: 'Send a report' }));
    await waitFor(() => {
      expect(called(calls, 'preview_crash_report')[0]?.args).toEqual({
        subject: { type: 'world', worldId: WORLD },
      });
    });
  });

  describe('every state', () => {
    const hosting = (more: Partial<NonNullable<WorldsState['hosting']>> = {}): WorldsState => ({
      ...idle,
      hosting: {
        room: ROOM,
        world: WORLD,
        phase: 'ready',
        players: ['Host_Player', 'Guest_One'],
        paths: {},
        pings: {},
        betterHost: null,
        ended: null,
        reopening: false,
        clean: true,
        health: null,
        ...more,
      },
    });
    const guest = (more: Partial<NonNullable<WorldsState['guest']>> = {}): WorldsState => {
      const state = guestIn(OTHER);
      return { ...state, guest: state.guest === null ? null : { ...state.guest, ...more } };
    };
    /** Tells the screen each state in turn; `see` checks what it says. */
    async function tell(states: readonly (readonly [WorldsState, string])[], answers = {}) {
      const at = states[0]?.[0] ?? idle;
      setup({ worlds_state: () => at, ...answers });
      await screen.findAllByText('Our base');
      for (const [state, text] of states) {
        await act(async () => {
          await emit('worlds://state', state);
        });
        expect(document.body).toHaveTextContent(text);
      }
    }
    const t = strings.worlds;

    it('says every problem of a start or a join in its own words', async () => {
      await tell(
        WORLDS_PROBLEMS.map((name) => [
          { ...idle, failed: name },
          t.problems[name].replace(/\s+/g, ' '),
        ]),
      );
    });

    it('says every error of the launcher itself in its own words', async () => {
      const codes = Object.keys(strings.errorCodes) as (keyof typeof strings.errorCodes)[];
      await tell(codes.map((code) => [{ ...idle, failed: code }, strings.errorCodes[code]]));
    });

    it('says every stage of getting a world ready', async () => {
      const stages = ['server', 'starting', 'opening', 'joining', 'backing_up', 'trying'] as const;
      await tell(
        stages.map((stage) => [
          {
            ...idle,
            preparing: { room: ROOM, stage, downloadedBytes: 0, totalBytes: 0 },
          },
          t.stages[stage],
        ]),
      );
    });

    it('says why the host refused the player, each in its own words', async () => {
      const refusals = Object.keys(t.refusals) as (keyof typeof t.refusals)[];
      await tell(
        refusals.map((refused) => [
          guest({ connected: false, refused, gaveUp: true }),
          t.refusals[refused],
        ]),
      );
    });

    it('says what goes on with a friend’s world, known here or not', async () => {
      const unknown = '9f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';
      await tell([
        [guest({ restarting: true }), t.guest.restarting],
        [guest({ path: 'relay' }), t.guest.route.relay],
        [guest({ room: unknown }), t.guest.titleUnknown],
        [guest({ room: unknown, connected: false }), t.guest.lost],
      ]);
    });

    it('says what goes on with the world opened here', async () => {
      const h = t.hosting;
      const restart = {
        at: 1_790_000_000,
        why: 'hung',
        mod: 'chunky',
        count: 2,
        limit: 3,
      } as const;
      await tell([
        [hosting({ phase: 'starting' }), 'is starting'],
        [hosting({ phase: 'stopping' }), h.closesNext],
        [hosting({ phase: 'restarting', restart }), h.friendsReturn],
        [hosting({ phase: 'restarting', restart: { ...restart, why: 'crashed' } }), 'crashed'],
        [hosting({ restart }), 'is open'],
        [hosting({ reopening: true }), h.reopeningShort],
      ]);
      const unknown = '9f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b';
      for (const [more, title] of [
        [{}, h.titleUnknown],
        [{ phase: 'starting' }, h.titleUnknownStarting],
        [{ phase: 'stopping' }, h.titleUnknownStopping],
        [{ phase: 'restarting' }, h.titleUnknownRestarting],
        [{ reopening: true }, h.titleUnknownReopening],
        [{ phase: 'exited', ended: 'stopped' }, h.titleUnknownClosed],
      ] as const) {
        await act(async () => {
          await emit('worlds://state', hosting({ room: unknown, ...more }));
        });
        expect(screen.getByText(title)).toBeInTheDocument();
      }
    });

    it('explains the open world and its last restart from "?"', async () => {
      const restart = {
        at: 1_790_000_000,
        why: 'hung',
        mod: 'chunky',
        count: 2,
        limit: 3,
      } as const;
      setup({ worlds_state: () => hosting({ restart }) });
      const band = within(await screen.findByRole('region', { name: 'World state' }));
      fireEvent.click(await band.findByRole('button', { name: /^Help/ }));
      expect(screen.getByRole('tooltip')).toHaveTextContent(t.hosting.hostPlays);
    });

    it('says why the world closed, each in its own words', async () => {
      const endings = [
        'server_exited',
        'session_lost',
        'room_gone',
        'guest_stayed',
        'gave_up',
      ] as const;
      await tell(
        endings.map((ended) => [hosting({ phase: 'exited', ended }), t.hosting.ended[ended]]),
      );
    });

    it('says which mod crashed the server, one the friends need too', async () => {
      const rescue = { crashes: 4, mod: 'create', modServerOnly: false, backup: null };
      await tell([
        [
          hosting({ phase: 'exited', ended: 'gave_up', clean: false, rescue }),
          t.hosting.rescue.modShared,
        ],
      ]);
      expect(document.body).toHaveTextContent(t.hosting.rescue.lastMinutes);
    });

    it('tells every kind of what happened in the rooms', async () => {
      const kinds = ['created', 'opened', 'joined', 'left', 'removed', 'banned', 'came', 'went'];
      setup({
        worlds_activity: () =>
          kinds.map((kind, i) => ({
            room: ROOM,
            kind,
            at: 1_760_000_000 + i,
            nick: kind === 'created' || kind === 'opened' ? null : 'Guest_One',
          })),
      });
      const feed = within(await screen.findByRole('region', { name: 'What’s new' }));
      expect((await feed.findAllByRole('listitem')).length).toBeGreaterThan(4);
    });

    it('says how a handoff of a world goes on this computer', async () => {
      const h = t.handoff;
      const status = (more: Partial<WorldsHandoffStatus>): WorldsState => ({
        ...idle,
        handoff: {
          room: ROOM,
          handoffId: 'h-1',
          role: 'source',
          phase: 'sending',
          bytes: 1_048_576,
          totalBytes: 4_194_304,
          files: 12,
          totalFiles: 48,
          error: null,
          ...more,
        },
      });
      setup({ worlds_state: () => status({ phase: 'preparing' }) });
      const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
      fireEvent.click(card.getByRole('button', { name: 'Details' }));
      await screen.findByRole('region', { name: 'Room settings' });
      for (const [more, text] of [
        [{ phase: 'preparing' }, h.phases.preparing],
        [{ phase: 'sending' }, 'Handing over'],
        [{ role: 'target', phase: 'receiving' }, 'Downloading'],
        [{ phase: 'committing' }, h.phases.committing],
        [{ phase: 'done' }, h.doneSource],
        [{ phase: 'failed' }, h.failed],
        [{ phase: 'failed', error: 'expired' }, h.expired],
        [{ role: 'target', phase: 'done' }, h.doneTarget],
      ] as const) {
        await act(async () => {
          await emit('worlds://state', status(more));
        });
        expect(document.body).toHaveTextContent(text);
      }
    });
  });

  it('leaves the relay-only switch to Settings', async () => {
    setup();
    await screen.findByRole('button', { name: 'Create a world' });
    expect(screen.queryByRole('switch', { name: 'Only connect through the relay' })).toBeNull();
    expect(screen.queryByRole('region', { name: 'Privacy' })).toBeNull();
  });

  it('shows the Worlds screen’s own server ad and asks again on Refresh', async () => {
    const ad = {
      id: '9',
      name: 'Northern Land',
      address: 'play.example.net',
      text: 'Survival with clans.',
      version: '26.3',
      versions: ['26.3'],
      icon: null,
      up: null,
      online: null,
      max: null,
      startsAt: null,
      endsAt: Math.floor(Date.now() / 1000) + 3600,
      weight: 10,
      erid: null,
      banner: null,
      licensed: null,
      tags: [],
    };
    const { calls } = setup({ feed_server_ads: () => ({ ads: [ad], stale: false }) });
    const tile = await screen.findByRole('article', { name: 'Ad: Northern Land' });
    expect(called(calls, 'feed_server_ads')[0]?.args).toEqual({ place: 'worlds', refresh: false });
    expect(tile).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => {
      expect(called(calls, 'feed_server_ads')[1]?.args).toEqual({ place: 'worlds', refresh: true });
    });
  });

  it('shows no ad when the service has none or cannot be reached', async () => {
    setup({
      feed_server_ads: () => {
        throw new Error('offline');
      },
    });
    await screen.findByRole('button', { name: 'Create a world' });
    await waitFor(() => {
      expect(screen.queryByRole('article', { name: /^Ad:/ })).toBeNull();
    });
  });

  it('joins a room with an invite code after a look', async () => {
    let wrong = true;
    const { calls } = setup({
      worlds_preview: () =>
        wrong
          ? Promise.reject(problem('invite_invalid'))
          : {
              room: OTHER,
              name: 'Friend world',
              ownerNick: 'Guest_One',
              members: 3,
              minecraft: '1.21.1',
              mods: null,
              hosting: false,
            },
      worlds_redeem: () => theirs,
      // The room just joined is in neither list yet: its page loads by itself.
      worlds_rooms: () => [mine],
      worlds_room: () => ({
        room: theirs,
        members: [{ account: ME, nick: 'Host_Player', role: 'member', state: 'active', joined: 1 }],
      }),
    });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Join with code' }));
    const dialog = within(screen.getByRole('dialog'));
    fireEvent.change(dialog.getByLabelText('Invite code or link'), {
      target: { value: 'not-a-code' },
    });
    fireEvent.click(dialog.getByRole('button', { name: 'Check' }));
    expect(await dialog.findByText(/This invite code is wrong,/)).toBeInTheDocument();
    expect(called(calls, 'worlds_redeem')).toHaveLength(0);

    wrong = false;
    fireEvent.click(dialog.getByRole('button', { name: 'Check' }));
    expect(
      await dialog.findByText('Friend world, by Guest_One · Minecraft 1.21.1 · 3 members'),
    ).toBeInTheDocument();
    fireEvent.click(dialog.getByRole('button', { name: 'Join room' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_redeem')).toHaveLength(1);
    });
    // The room's title keeps the focus while the page comes in.
    const title = await screen.findByRole('heading', { level: 2, name: 'Friend world' });
    await waitFor(() => {
      expect(title).toHaveFocus();
    });
  });

  it('sends an invite code once however often the form is sent', async () => {
    const { calls } = setup({
      worlds_preview: () => ({
        room: OTHER,
        name: 'Friend world',
        ownerNick: 'Guest_One',
        members: 3,
        minecraft: '1.21.1',
        mods: null,
        hosting: false,
      }),
      worlds_redeem: () => new Promise(() => {}),
    });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Join with code' }));
    const dialog = within(screen.getByRole('dialog'));
    const field = dialog.getByLabelText('Invite code or link');
    const form = field.closest('form') as HTMLFormElement;
    fireEvent.change(field, { target: { value: 'a-code' } });
    fireEvent.submit(form);
    fireEvent.submit(form);
    fireEvent.click(await dialog.findByRole('button', { name: 'Join room' }));
    // Enter in the field while the room is joined asks nothing again.
    fireEvent.submit(form);
    fireEvent.click(dialog.getByRole('button', { name: 'Join room' }));
    expect(called(calls, 'worlds_preview')).toHaveLength(1);
    expect(called(calls, 'worlds_redeem')).toHaveLength(1);
  });

  it('creates a world only with the EULA accepted', async () => {
    const { calls } = setup({ worlds_create: () => mine, worlds_accept_eula: () => local });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Create a world' }));
    const dialog = within(screen.getByRole('dialog'));
    fireEvent.change(dialog.getByLabelText('World name'), { target: { value: ' New world ' } });
    // Small groups by default with larger choices up to 20; the seed says what empty means inside the field.
    fireEvent.click(dialog.getByRole('button', { name: 'More settings' }));
    const most = dialog.getByLabelText('Max players');
    expect(most).toHaveValue('5');
    expect(
      within(most)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['2', '3', '4', '5', '6', '7', '8', '9', '10', '12', '15', '20']);
    expect(dialog.getByLabelText('Seed')).toHaveAttribute(
      'placeholder',
      'Leave empty for a random world.',
    );
    fireEvent.change(most, { target: { value: '7' } });
    const create = dialog.getByRole('button', { name: 'Create' });
    // The EULA box comes ticked; without it nothing is made.
    const eula = dialog.getByLabelText('I accept the Minecraft EULA');
    expect(eula).toBeChecked();
    fireEvent.click(eula);
    expect(create).toBeDisabled();
    // The question mark beside the box opens the EULA; no separate button.
    expect(dialog.queryByText('Read the Minecraft EULA')).toBeNull();
    fireEvent.click(dialog.getByRole('button', { name: 'Read the Minecraft EULA' }));
    expect(called(calls, 'open_external')).toHaveLength(1);
    fireEvent.click(dialog.getByLabelText('I accept the Minecraft EULA'));
    await waitFor(() => {
      expect(create).toBeEnabled();
    });
    fireEvent.click(create);
    await waitFor(() => {
      expect(called(calls, 'worlds_accept_eula')).toEqual([
        { cmd: 'worlds_accept_eula', args: { world: WORLD } },
      ]);
    });
    const payload = called(calls, 'worlds_create')[0]?.args.payload as {
      name: string;
      settings: { maxPlayers: number };
    };
    expect(payload.name).toBe('New world');
    expect(payload.settings.maxPlayers).toBe(7);
  });

  it('takes a waiting world that left with its player for no made one', async () => {
    const waiting = {
      id: 'w-1',
      name: 'Mod island',
      instanceId: 'i-1',
      mods: [{ name: 'BelowLand-2.3.jar', state: 'checking', passed: false }],
      blocked: false,
      slow: false,
      failed: null,
    };
    const { calls, now } = setup({ worlds_state: () => ({ ...idle, waiting: [waiting] }) });
    await screen.findByText('Mod island');
    const asked = called(calls, 'worlds_rooms').length;
    // Another player signs in over this one: their rooms are read, once.
    now({
      account: accountFixture({
        launcherAccount: {
          id: FRIEND,
          nick: 'Guest_One',
          emailVerified: true,
          signingIn: false,
          needsSignIn: false,
          problem: null,
          phoneOperationId: null,
        },
      }),
    });
    await act(async () => {
      await emit('worlds://state', idle);
    });
    expect(screen.queryByText('Mod island')).toBeNull();
    expect(called(calls, 'worlds_rooms')).toHaveLength(asked + 1);
  });

  it('keeps a world waiting for its mods in the list, and shows its room once made', async () => {
    const waiting = (state: string, more = {}, passed = false) => ({
      id: 'w-1',
      name: 'Mod island',
      instanceId: 'i-1',
      mods: [{ name: 'BelowLand-2.3.jar', state, passed }],
      blocked: false,
      slow: false,
      failed: null,
      ...more,
    });
    const { calls } = setup(
      { worlds_state: () => ({ ...idle, waiting: [waiting('searching')] }) },
      true,
      {},
      [instanceFixture({ id: 'i-1', health: 'ready' })],
    );
    const row = () => screen.getByText('Mod island').closest('li') as HTMLElement;
    await screen.findByText('Mod island');
    expect(row()).toHaveTextContent('waiting for \u2068BelowLand\u2069');
    expect(row()).toHaveTextContent('Your world will be created as soon as it’s ready.');
    expect(within(row()).queryByRole('button', { name: 'Open the game' })).toBeNull();
    // The check takes long: the row says how to play together meanwhile.
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('checking', { slow: true })] });
    });
    expect(row()).toHaveTextContent('The check is taking a while');
    within(row()).getByRole('button', { name: 'Open the game' });
    // The mods came, but the installation's game holds its files.
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('ready', { blocked: true })] });
    });
    expect(row()).toHaveTextContent('Your world will be created once the game is closed.');
    // Nowhere to be found: it stops, and one press sends it to friends with the world.
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('not_found')] });
    });
    expect(row()).toHaveTextContent('world wasn’t created');
    expect(row()).toHaveTextContent('\u2068BelowLand\u2069 isn’t in the catalog.');
    expect(within(row()).queryByRole('button', { name: 'Open the game' })).toBeNull();
    fireEvent.click(within(row()).getByRole('button', { name: 'Send the mod' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_pass_mods')[0]?.args).toEqual({ id: 'w-1' });
    });
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('checking', {}, true)] });
    });
    expect(row()).toHaveTextContent('We’re checking your mod.');
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('refused', {}, true)] });
    });
    expect(row()).toHaveTextContent('\u2068BelowLand\u2069 didn’t pass our check.');
    within(row()).getByRole('button', { name: 'Show files' });
    // The catalog does not take it: friends install it themselves.
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('not_found', {}, true)] });
    });
    expect(within(row()).queryByRole('button', { name: 'Send the mod' })).toBeNull();
    expect(row()).toHaveTextContent('We couldn’t find \u2068BelowLand\u2069.');
    within(row()).getByRole('button', { name: 'Open the game' });
    // Another of its mods is harmful: the game with them is not offered.
    const failed = {
      code: 'INVALID_INPUT',
      message:
        'The catalog blocks these mods as harmful: x.jar. Remove them from the installation.',
      retryable: false,
      diagnosticId: 'd-1',
    };
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [waiting('not_found', { failed })] });
    });
    expect(row()).toHaveTextContent('blocks these mods as harmful');
    expect(within(row()).queryByRole('button', { name: 'Open the game' })).toBeNull();
    fireEvent.click(within(row()).getByRole('button', { name: 'Remove' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_waiting_drop')[0]?.args).toEqual({ id: 'w-1' });
    });
    const asked = called(calls, 'worlds_rooms').length;
    await act(async () => {
      await emit('worlds://state', idle);
    });
    expect(called(calls, 'worlds_rooms')).toHaveLength(asked);
    // One that was made is a room now: the list is read again.
    await act(async () => {
      await emit('worlds://state', { ...idle, waiting: [{ ...waiting('checking'), id: 'w-2' }] });
    });
    await act(async () => {
      await emit('worlds://state', idle);
    });
    await waitFor(() => {
      expect(called(calls, 'worlds_rooms')).toHaveLength(asked + 1);
    });
  });

  it('makes a world with the mods of an installation, on its version', async () => {
    const { calls } = setup({
      worlds_versions: () => [
        { id: '26.3', name: null },
        { id: '1.21.1', name: null },
      ],
      worlds_mod_sources: () => ({
        fit: [
          {
            instanceId: 'a8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
            name: 'Create pack',
            minecraft: '1.20.1',
            loader: { kind: 'neoforge', version: '47.1.3' },
            mods: 112,
          },
          {
            instanceId: 'b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
            name: 'Fabric pack',
            minecraft: '1.21.1',
            loader: { kind: 'fabric', version: '0.17.2' },
            mods: 1,
          },
        ],
        unfit: [
          {
            instanceId: 'c8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
            name: 'Shaders',
            minecraft: '1.21.4',
            loader: 'optifine',
            reason: 'no_server',
          },
        ],
      }),
      worlds_create: () => mine,
      worlds_accept_eula: () => local,
    });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Create a world' }));
    const dialog = within(screen.getByRole('dialog'));
    expect(dialog.getByRole('radio', { name: /No mods/ })).toBeChecked();
    fireEvent.click(dialog.getByRole('radio', { name: /With mods/ }));
    const pick = within(await dialog.findByRole('radiogroup', { name: 'Installation with mods' }));
    // The first that fits is taken; its version is the world's.
    expect(pick.getByRole('radio', { name: /Create pack/ })).toBeChecked();
    expect(pick.getByText('112 mods')).toBeInTheDocument();
    expect(pick.getByText('1 mod')).toBeInTheDocument();
    expect(dialog.getByText('1 more installation won’t work')).toBeInTheDocument();
    expect(dialog.getByText('OptiFine has no server')).toBeInTheDocument();
    fireEvent.click(pick.getByRole('radio', { name: /Fabric pack/ }));
    await waitFor(() => {
      expect(dialog.getByLabelText('Minecraft version')).toHaveValue('1.21.1');
    });
    // The note on mods says it in "?" by Mods.
    fireEvent.click(dialog.getByRole('button', { name: 'Help: Mods' }));
    expect(screen.getByRole('tooltip')).toHaveTextContent(
      /The world uses this installation’s mods/,
    );
    expect(dialog.getByLabelText('Minecraft version')).toHaveValue('1.21.1');
    expect(dialog.getByLabelText('Minecraft version')).toBeDisabled();
    expect(dialog.getByRole('option', { name: '1.21.1, from the installation' })).toBeTruthy();
    fireEvent.click(dialog.getByRole('button', { name: 'More settings' }));
    expect(dialog.queryByLabelText('Show snapshots')).toBeNull();
    fireEvent.change(dialog.getByLabelText('World name'), { target: { value: 'Modded' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Create' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_create')).toHaveLength(1);
    });
    const payload = called(calls, 'worlds_create')[0]?.args.payload as {
      minecraft: string;
      instanceId: string | null;
    };
    expect(payload.minecraft).toBe('1.21.1');
    expect(payload.instanceId).toBe('b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c');
  });

  it('says why no installation makes a world with mods and offers to make one', async () => {
    const asked: string[] = [];
    const { calls } = setup(
      {
        worlds_mod_sources: () => ({
          fit: [],
          unfit: [
            {
              instanceId: 'a8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
              name: 'Survival',
              minecraft: '1.21.1',
              loader: null,
              reason: 'no_loader',
            },
            {
              instanceId: 'b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
              name: 'Snapshot',
              minecraft: '26.4-pre1',
              loader: 'fabric',
              reason: 'untested',
            },
          ],
        }),
        worlds_create: () => mine,
      },
      true,
      {
        onNeedMods: (way) => {
          asked.push(way);
        },
      },
    );
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Create a world' }));
    const dialog = within(screen.getByRole('dialog'));
    fireEvent.click(dialog.getByRole('radio', { name: /With mods/ }));
    await dialog.findByText('You don’t have an installation you can use for a modded world yet');
    expect(dialog.getByText('Why your installations won’t work')).toBeInTheDocument();
    expect(dialog.getByText('No mod loader')).toBeInTheDocument();
    expect(dialog.getByText('Minecraft 1.21.1')).toBeInTheDocument();
    expect(dialog.getByText('This version hasn’t been tested with mods yet')).toBeInTheDocument();
    expect(dialog.getByText('26.4 Pre-release 1 · Fabric')).toBeInTheDocument();
    // Nothing to make the world from: no version, no Create.
    expect(dialog.getByLabelText('Minecraft version')).toHaveValue('');
    fireEvent.change(dialog.getByLabelText('World name'), { target: { value: 'Modded' } });
    expect(dialog.getByRole('button', { name: 'Create' })).toBeDisabled();
    fireEvent.click(dialog.getByRole('button', { name: 'Pick a modpack' }));
    expect(asked).toEqual(['pack']);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(called(calls, 'worlds_create')).toHaveLength(0);
  });

  it('opens again with mods from the installation made for it', async () => {
    setup(
      {
        worlds_mod_sources: () => ({
          fit: [
            {
              instanceId: 'a8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
              name: 'Older',
              minecraft: '1.20.1',
              loader: { kind: 'fabric', version: '0.17.2' },
              mods: 4,
            },
            {
              instanceId: 'b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
              name: 'New one',
              minecraft: '1.21.1',
              loader: { kind: 'fabric', version: '0.17.2' },
              mods: 0,
            },
          ],
          unfit: [],
        }),
      },
      true,
      { initialCreate: { source: 'b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c' } },
    );
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByRole('radio', { name: /With mods/ })).toBeChecked();
    await waitFor(() => {
      expect(dialog.getByRole('radio', { name: /New one/ })).toBeChecked();
    });
    expect(dialog.getByText('0 mods')).toBeInTheDocument();
  });

  it('lists snapshots only when asked, with what they mean', async () => {
    const { calls } = setup({
      worlds_versions: (args) =>
        (args.snapshots === true ? ['26.1-snapshot-2', '1.21.1'] : ['1.21.1']).map((id) => ({
          id,
          name: null,
        })),
      worlds_create: () => mine,
      worlds_accept_eula: () => local,
    });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Create a world' }));
    const dialog = within(screen.getByRole('dialog'));
    await waitFor(() => {
      expect(dialog.getByLabelText('Minecraft version')).toHaveValue('1.21.1');
    });
    expect(dialog.queryByText(/Snapshots are test versions/)).toBeNull();
    fireEvent.click(dialog.getByRole('button', { name: 'More settings' }));
    fireEvent.click(dialog.getByLabelText('Show snapshots'));
    await dialog.findByText(/Snapshots are test versions/);
    await dialog.findByRole('option', { name: '26.1-snapshot-2' });
    expect(called(calls, 'worlds_versions').map((c) => c.args.snapshots)).toEqual([false, true]);
    fireEvent.change(dialog.getByLabelText('Minecraft version'), {
      target: { value: '26.1-snapshot-2' },
    });
    fireEvent.change(dialog.getByLabelText('World name'), { target: { value: 'Test' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Create' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_create')).toHaveLength(1);
    });
    const payload = called(calls, 'worlds_create')[0]?.args.payload as { minecraft: string };
    expect(payload.minecraft).toBe('26.1-snapshot-2');
  });

  it('lists the special versions with a server only when asked, by name', async () => {
    const { calls } = setup({
      worlds_versions: (args) => [
        { id: '1.21.1', name: null },
        ...(args.special === true
          ? [
              { id: '24w14potato', name: '24w14potato' },
              { id: 'combat-8c', name: 'Combat Test 8c' },
            ]
          : []),
      ],
      worlds_create: () => mine,
      worlds_accept_eula: () => local,
    });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Create a world' }));
    const dialog = within(screen.getByRole('dialog'));
    await waitFor(() => {
      expect(dialog.getByLabelText('Minecraft version')).toHaveValue('1.21.1');
    });
    expect(dialog.queryByRole('group', { name: 'Special' })).toBeNull();
    expect(dialog.queryByText(/unusual Minecraft releases/)).toBeNull();
    fireEvent.click(dialog.getByRole('button', { name: 'More settings' }));
    fireEvent.click(dialog.getByLabelText('Show special versions'));
    await dialog.findByText(/unusual Minecraft releases/);
    const group = within(await dialog.findByRole('group', { name: 'Special' }));
    expect(group.getAllByRole('option').map((o) => o.textContent)).toEqual([
      '24w14potato',
      'Combat Test 8c',
    ]);
    expect(called(calls, 'worlds_versions').map((c) => c.args)).toEqual([
      { snapshots: false, special: false },
      { snapshots: false, special: true },
    ]);
    // The version stays the one chosen.
    expect(dialog.getByLabelText('Minecraft version')).toHaveValue('1.21.1');
    fireEvent.change(dialog.getByLabelText('Minecraft version'), {
      target: { value: 'combat-8c' },
    });
    fireEvent.change(dialog.getByLabelText('World name'), { target: { value: 'Combat' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Create' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_create')).toHaveLength(1);
    });
    const payload = called(calls, 'worlds_create')[0]?.args.payload as { minecraft: string };
    expect(payload.minecraft).toBe('combat-8c');
  });

  it('manages members and makes invite codes on a room page', async () => {
    let removed = false;
    const { calls } = setup({
      worlds_invite: () => ({
        invite: { id: 'i', created: 1, expires: 1_760_086_400, maxUses: 1, uses: 0 },
        code: 'abcdefghijklmnopqrstuv',
      }),
      worlds_moderate: () => {
        removed = true;
        return null;
      },
      worlds_room: () => ({
        room: mine,
        members: [
          { account: ME, nick: 'Host_Player', role: 'owner', state: 'active', joined: 1 },
          {
            account: FRIEND,
            nick: 'Guest_One',
            role: 'member',
            state: removed ? 'removed' : 'active',
            joined: 2,
          },
        ],
      }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    const open = card.getByRole('button', { name: 'Details' });
    open.focus();
    fireEvent.click(open);
    // The room's page is its own screen, its name the title that takes the focus.
    const title = await screen.findByRole('heading', { level: 2, name: 'Our base' });
    await waitFor(() => {
      expect(title).toHaveFocus();
    });
    const members = within(await screen.findByRole('region', { name: 'Members 2' }));
    const self = within(members.getByText('Host_Player').closest('li') as HTMLElement);
    expect(self.getByText('You')).toBeInTheDocument();
    expect(self.queryByRole('button')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Create code' }));
    expect(await screen.findByText('abcdefghijklmnopqrstuv')).toBeInTheDocument();
    expect(called(calls, 'worlds_invite')[0]?.args).toEqual({ room: ROOM, hours: 24, uses: 1 });

    // The owner is never offered to be removed, and cannot leave: their menu has the
    // connection check and, for the world kept here, moving it to a server of their own.
    expect(members.getAllByRole('button', { name: /^Actions for/ })).toHaveLength(1);
    const roomMenu = screen.getByRole('button', { name: 'Room actions' });
    fireEvent.click(roomMenu);
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual([
      'Connection check',
      'Move to your own server',
    ]);
    fireEvent.click(roomMenu);

    // Removing asks first, in place, from the member's menu.
    const actions = members.getByRole('button', { name: 'Actions for Guest_One' });
    actions.focus();
    fireEvent.click(actions);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }));
    const question = within(screen.getByRole('alertdialog', { name: 'Guest_One' }));
    expect(question.getByText(/Remove \u2068Guest_One\u2069 from the room/)).toBeInTheDocument();
    fireEvent.click(question.getByRole('button', { name: 'Remove' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_moderate')[0]?.args).toEqual({
        room: ROOM,
        account: FRIEND,
        action: 'remove',
      });
    });
    // The question closes once the page shows the member gone: the list has the focus
    // the row's buttons took along.
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    expect(members.getByText('Not in the room')).toBeInTheDocument();
    expect(members.queryByRole('button', { name: 'Actions with Guest_One' })).toBeNull();
    await waitFor(() => {
      expect(screen.getByRole('list', { name: 'Members' })).toHaveFocus();
    });

    // Back to the rooms: the room's Open has the focus again.
    fireEvent.click(screen.getByRole('button', { name: 'Back to rooms' }));
    const again = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    await waitFor(() => {
      expect(again.getByRole('button', { name: 'Details' })).toHaveFocus();
    });
  });

  it('lets a member leave the room from its menu, and moderates only lower roles', async () => {
    const OTHER_MANAGER = '33333333-3333-4333-8333-333333333333';
    const PLAYER = '44444444-4444-4444-8444-444444444444';
    const { calls } = setup({
      worlds_room: () => ({
        room: { ...theirs, role: 'manager' },
        members: [
          { account: FRIEND, nick: 'Guest_One', role: 'owner', state: 'active', joined: 1 },
          { account: ME, nick: 'Host_Player', role: 'manager', state: 'active', joined: 2 },
          { account: OTHER_MANAGER, nick: 'Second', role: 'manager', state: 'active', joined: 3 },
          { account: PLAYER, nick: 'Player_3', role: 'member', state: 'active', joined: 4 },
          { account: 'gone', nick: 'Gone_4', role: 'member', state: 'banned', joined: 5 },
        ],
      }),
      worlds_leave_room: () => null,
    });
    const card = within((await screen.findByText('Friend world')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const members = within(await screen.findByRole('region', { name: 'Members 4' }));
    // A manager moderates lower-role members only: not the owner, not another manager, not itself.
    expect(members.getAllByRole('button', { name: /^Actions for/ })).toHaveLength(2);
    const player = within(members.getByText('Player_3').closest('li') as HTMLElement);
    const playerMenu = player.getByRole('button', { name: 'Actions for Player_3' });
    fireEvent.click(playerMenu);
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual([
      'Remove',
      'Ban',
    ]);
    fireEvent.click(playerMenu);
    const gone = within(members.getByText('Gone_4').closest('li') as HTMLElement);
    expect(gone.getByText('Banned')).toBeInTheDocument();
    const goneMenu = gone.getByRole('button', { name: 'Actions for Gone_4' });
    fireEvent.click(goneMenu);
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Unban']);
    fireEvent.click(goneMenu);

    const menu = screen.getByRole('button', { name: 'Room actions' });
    fireEvent.click(menu);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Leave room' }));
    const question = within(await screen.findByRole('alertdialog', { name: 'Friend world' }));
    // "No" gives the focus back to the menu.
    fireEvent.click(question.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(menu).toHaveFocus();
    });
    fireEvent.click(menu);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Leave room' }));
    const again = within(await screen.findByRole('alertdialog', { name: 'Friend world' }));
    fireEvent.click(again.getByRole('button', { name: 'Leave room' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_leave_room')[0]?.args).toEqual({ room: OTHER });
    });
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Worlds with friends' }),
    ).toBeInTheDocument();
  });

  it('puts Play and Close the world in the head of the room this computer hosts', async () => {
    const hosting = {
      room: ROOM,
      world: WORLD,
      phase: 'ready',
      players: ['Host_Player', 'Guest_One'],
      paths: { Guest_One: 'relay' },
      pings: { Guest_One: 87, Host_Player: 'junk' },
      betterHost: { nick: 'Guest_One', worstMs: 120, nowMs: 190 },
      ended: null,
      reopening: false,
      clean: null,
      health: { tps: 18, tickUs: 55_400, memoryMib: 1536, heapMib: 2048, behind: 2 },
    };
    setup({
      worlds_state: () => ({ ...idle, hosting }),
      worlds_room: () => ({
        room: mine,
        members: [
          { account: ME, nick: 'Host_Player', role: 'owner', state: 'active', joined: 1 },
          {
            account: FRIEND,
            nick: 'Guest_One',
            role: 'member',
            state: 'active',
            joined: 2,
            playing: true,
          },
        ],
      }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    await screen.findByRole('heading', { level: 2, name: 'Our base' });
    const band = within(screen.getByRole('region', { name: 'World state' }));
    expect(band.getByText('\u2068Our base\u2069 is open')).toBeInTheDocument();
    // How the server keeps up, for the owner.
    expect(
      band.getByText('18 TPS, 55.4 ms per tick · Memory: 1.5 GiB of 2.0 GiB'),
    ).toBeInTheDocument();
    expect(
      band.getByText('The server can’t keep up: it fell behind 2 times in 10 minutes.'),
    ).toBeInTheDocument();
    // How to play in it opens from "?" by the title, the band's only button.
    expect(band.getAllByRole('button')).toHaveLength(1);
    expect(band.getByRole('button', { name: /Our base.+ is open$/ })).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Play' })).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Close world' })).toBeInTheDocument();
    // Who is in the world, by the host's own list.
    const members = within(await screen.findByRole('region', { name: 'Members 2' }));
    const guest = within(members.getByText('Guest_One').closest('li') as HTMLElement);
    expect(guest.getByText('In the world')).toBeInTheDocument();
    // How the guest reaches this computer, with its ping; the host plays here and has
    // no path.
    expect(guest.getByText('Connected through a relay · 87 ms')).toBeInTheDocument();
    // Who would host with smaller pings, though the world stays here.
    expect(
      members.getByText(
        'Pings would be lower if \u2068Guest_One\u2069 opened this world: the highest in the room would be about 120 ms instead of 190 ms.',
      ),
    ).toBeInTheDocument();
    const host = within(members.getByText('Host_Player').closest('li') as HTMLElement);
    expect(host.getByText('In the world')).toBeInTheDocument();
    expect(host.queryByText(/^Connected/)).toBeNull();
    // Closed here: nobody is in the world, whatever the service said a moment ago.
    await act(async () => {
      await emit('worlds://state', { ...idle, hosting: { ...hosting, ended: 'stopped' } });
    });
    expect(guest.queryByText('In the world')).toBeNull();
    expect(host.queryByText('In the world')).toBeNull();
  });

  it("marks who is in a friend's world by what worlds.lapi.sh says", async () => {
    setup({
      worlds_room: () => ({
        room: theirs,
        members: [
          {
            account: FRIEND,
            nick: 'Guest_One',
            role: 'owner',
            state: 'active',
            joined: 1,
            playing: false,
          },
          {
            account: ME,
            nick: 'Host_Player',
            role: 'member',
            state: 'active',
            joined: 2,
            playing: true,
          },
        ],
      }),
    });
    const card = within((await screen.findByText('Friend world')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const members = within(await screen.findByRole('region', { name: 'Members 2' }));
    const self = within(members.getByText('Host_Player').closest('li') as HTMLElement);
    expect(self.getByText('In the world')).toBeInTheDocument();
    expect(self.getByText('You')).toBeInTheDocument();
    const owner = within(members.getByText('Guest_One').closest('li') as HTMLElement);
    expect(owner.queryByText('In the world')).toBeNull();
  });

  it('sends a fresh invite code to a friend in a direct chat', async () => {
    const { calls } = setup({
      worlds_invite: () => ({
        invite: { id: 'i', created: 1, expires: 1_760_086_400, maxUses: 1, uses: 0 },
        code: 'abcdefghijklmnopqrstuv',
      }),
      friends_state: () => ({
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
      }),
      friends_open_direct: () => 'chat-1',
      friends_send: () => ({ id: 1, room: 'chat-1', sender: ME, body: '', created: 1 }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Create code' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Send in chat' }));
    expect(await screen.findByText('Code sent to \u2068Guest_One\u2069.')).toBeInTheDocument();
    expect(called(calls, 'friends_open_direct')[0]?.args).toEqual({ id: FRIEND });
    expect(called(calls, 'friends_send')[0]?.args).toEqual({
      room: 'chat-1',
      body: '🌍 world abcdefghijklmnopqrstuv',
    });
  });

  it('offers to write to a friend in the room and to ask anyone else to be friends', async () => {
    const STRANGER = '55555555-5555-4555-8555-555555555555';
    const { calls } = setup({
      worlds_room: () => ({
        room: { ...theirs, role: 'member' },
        members: [
          { account: FRIEND, nick: 'Guest_One', role: 'owner', state: 'active', joined: 1 },
          { account: ME, nick: 'Host_Player', role: 'member', state: 'active', joined: 2 },
          { account: STRANGER, nick: 'Stranger_9', role: 'member', state: 'active', joined: 3 },
        ],
      }),
      friends_state: () => ({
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
      }),
      friends_open_direct: () => 'chat-1',
      friends_request: () => 'sent',
    });
    const card = within((await screen.findByText('Friend world')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const members = within(await screen.findByRole('region', { name: 'Members 3' }));
    // Nothing to do with oneself; a press anywhere on another member's row opens its menu.
    const self = within(members.getByText('Host_Player').closest('li') as HTMLElement);
    expect(self.queryByRole('button')).toBeNull();
    fireEvent.click(members.getByText('Guest_One'));
    expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Message']);
    fireEvent.click(screen.getByRole('menuitem', { name: 'Message' }));
    await waitFor(() => {
      expect(called(calls, 'friends_open_direct')[0]?.args).toEqual({ id: FRIEND });
    });

    fireEvent.click(members.getByRole('button', { name: 'Actions for Stranger_9' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Add friend' }));
    expect(await members.findByText('Request sent to \u2068Stranger_9\u2069.')).toBeInTheDocument();
    expect(called(calls, 'friends_request')[0]?.args).toEqual({ nick: 'Stranger_9' });
  });

  it('shows the owner how each guest reaches the world, without nicks in the report', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.assign(navigator, { clipboard: { writeText } });
    setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'ready',
          players: ['Host_Player', 'Guest_One', 'Far_Guest'],
          paths: { Guest_One: 'direct', Far_Guest: 'relay' },
          pings: { Guest_One: 23, Far_Guest: 96 },
          betterHost: null,
          ended: null,
          reopening: false,
          clean: null,
        },
      }),
      worlds_connection: () => ({
        relays: [],
        measuredSecs: null,
        guest: null,
        network: { udp: true, ipv6: false, portsVary: true, captive: false },
      }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Room actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Connection check' }));
    const check = within(await screen.findByRole('dialog', { name: 'Connection check' }));
    const guests = within(await check.findByRole('region', { name: 'Guests in the world' }));
    // The pings count up to their values.
    await waitFor(
      () => {
        expect(guests.getAllByRole('listitem').map((row) => row.textContent)).toEqual([
          expect.stringMatching(/Guest_One.*Connected directly.*23 ms/),
          expect.stringMatching(/Far_Guest.*Connected through a relay.*96 ms/),
        ]);
      },
      { timeout: 15_000 },
    );
    expect(check.getByText(/Why some go through a relay/)).toBeInTheDocument();
    expect(check.getByText(/guests’ computers can’t reach it/)).toBeInTheDocument();
    fireEvent.click(check.getByRole('button', { name: /Copy report/ }));
    await check.findByText('Report copied');
    const text = (writeText.mock.calls[0] as unknown as [string])[0];
    expect(text).toContain('Hosting: open');
    expect(text).toContain('Guests: direct 23 ms, relay 96 ms');
    expect(text).not.toMatch(/Guest_One|Far_Guest|Host_Player/);
  });

  it('gives a room a picture its members see, and draws only a known one', async () => {
    let icon: unknown = { key: 'url(x)', ground: 'red' };
    const { calls } = setup({
      worlds_rooms: () => [{ ...mine, icon }, theirs],
      worlds_room: () => ({ room: { ...mine, icon }, members: [] }),
      worlds_set_icon: (args) => {
        icon = args.icon;
        return { ...mine, icon };
      },
    });
    const row = (await screen.findByText('Our base')).closest('li') as HTMLElement;
    // A picture the interface does not know is drawn as the launcher's own choice.
    expect(row.innerHTML).not.toMatch(/url\(|red/);
    fireEvent.click(within(row).getByRole('button', { name: 'Details' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Change room icon' }));
    const picker = within(await screen.findByRole('dialog', { name: 'Icon' }));
    fireEvent.click(picker.getByRole('button', { name: 'Sand' }));
    fireEvent.click(picker.getByRole('button', { name: 'Blue' }));
    fireEvent.click(picker.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_set_icon')[0]?.args).toEqual({
        room: ROOM,
        revision: mine.revision,
        icon: { key: 'sand', ground: '#dde9f6' },
      });
    });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Icon' })).toBeNull();
    });
  });

  it('lists the computers and signs another one out after asking', async () => {
    let devices = [
      { id: 'd-1', name: 'Windows x86_64', created: 1_760_000_000, current: true },
      { id: 'd-2', name: 'Linux aarch64', created: 1_760_000_000, current: false },
    ];
    const { calls } = setup({
      worlds_devices: () => devices,
      worlds_revoke_device: () => {
        devices = devices.filter((d) => d.id !== 'd-2');
        return null;
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Computers' }));
    const dialog = within(
      await screen.findByRole('dialog', { name: 'Computers using your worlds' }),
    );
    expect(await dialog.findByText('This computer')).toBeInTheDocument();
    // This computer cannot be signed out from here; another one can.
    expect(dialog.getAllByRole('button', { name: 'Sign out' })).toHaveLength(1);
    fireEvent.click(dialog.getByRole('button', { name: 'Sign out' }));
    expect(dialog.getByText('Sign out on Linux aarch64?')).toBeInTheDocument();
    fireEvent.click(dialog.getByRole('button', { name: 'Sign out' }));
    await waitFor(() => {
      expect(dialog.queryByText('Linux aarch64')).toBeNull();
    });
    expect(called(calls, 'worlds_revoke_device')[0]?.args).toEqual({ device: 'd-2' });
  });

  it('imports a single-player world as a copy, with the EULA accepted', async () => {
    const INSTANCE = '33333333-3333-4333-8333-333333333333';
    const { calls } = setup({
      worlds_importable: () => [
        {
          instanceId: INSTANCE,
          instanceName: 'Vanilla',
          minecraft: '1.21.1',
          loader: null,
          saves: ['Home', 'Far'],
        },
      ],
      worlds_import: () => mine,
      worlds_accept_eula: () => local,
    });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Import a world' }));
    const dialog = within(await screen.findByRole('dialog'));
    const name = await dialog.findByLabelText('World name');
    expect(name).toHaveValue('Home');
    // The name follows the chosen world.
    fireEvent.change(dialog.getByLabelText('World'), { target: { value: 'Far' } });
    expect(name).toHaveValue('Far');
    const submit = dialog.getByRole('button', { name: 'Import' });
    expect(dialog.getByLabelText('I accept the Minecraft EULA')).toBeChecked();
    fireEvent.click(submit);
    await waitFor(() => {
      expect(called(calls, 'worlds_accept_eula')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_import')[0]?.args).toEqual({
      payload: { instanceId: INSTANCE, save: 'Far', name: 'Far', description: '' },
    });
  });

  it('says when nothing can be imported', async () => {
    setup({ worlds_importable: () => [] });
    await screen.findByText('Our base');
    fireEvent.click(screen.getByRole('button', { name: 'Import a world' }));
    expect(
      await screen.findByText(/None of your installations has a single-player/),
    ).toBeInTheDocument();
  });

  it('counts the rooms and says whether each is open as a tag, its facts in one line', async () => {
    setup({
      worlds_local: () => [{ ...local, loader: { kind: 'fabric', version: '0.17.2' }, mods: 12 }],
    });
    const rooms = await screen.findByRole('region', { name: 'Rooms 2' });
    const base = within((await within(rooms).findByText('Our base')).closest('li') as HTMLElement);
    expect(base.getByText('Closed')).toBeInTheDocument();
    expect(
      await base.findByText(
        '\u2068Host_Player\u2069 · Minecraft 1.21.1 · 2 members · 12 mods · on this computer',
      ),
    ).toBeInTheDocument();
    // "Open" names its room for assistive technology.
    expect(base.getByRole('button', { name: 'Details' })).toHaveAccessibleDescription('Our base');
    // A friend's room: no "kept" fact, and no mods count while its pack does not say.
    const friend = within(screen.getByText('Friend world').closest('li') as HTMLElement);
    expect(friend.queryByText(/computer$/)).toBeNull();
    expect(friend.queryByText(/mods$/)).toBeNull();
  });

  it('says how many mods a closed room played the last time', async () => {
    setup({
      worlds_rooms: () => [mine, { ...theirs, hosting: false, online: 0, mods: 7 }],
    });
    const friend = within((await screen.findByText('Friend world')).closest('li') as HTMLElement);
    expect(friend.getByText('Closed')).toBeInTheDocument();
    expect(friend.getByText(/ · 7 mods$/)).toBeInTheDocument();
    // A vanilla room says nothing of mods.
    const base = within(screen.getByText('Our base').closest('li') as HTMLElement);
    expect(base.queryByText(/mods/)).toBeNull();
  });

  it('lists the single-player worlds and imports one from its row without reading them again', async () => {
    const INSTANCE = '33333333-3333-4333-8333-333333333333';
    const { calls } = setup({
      worlds_importable: () => [
        {
          instanceId: INSTANCE,
          instanceName: 'Vanilla',
          minecraft: '1.21.1',
          loader: null,
          saves: ['Home', 'Far'],
          // Far could not be counted.
          sizes: [312 * 1024 * 1024, null],
        },
      ],
      worlds_import: () => mine,
      worlds_accept_eula: () => local,
    });
    const panel = within(await screen.findByRole('region', { name: 'Your single-player worlds' }));
    const home = within((await panel.findByText('Home')).closest('li') as HTMLElement);
    expect(home.getByText('\u2068Vanilla\u2069, Minecraft 1.21.1, 312.0 MiB')).toBeInTheDocument();
    const far = within(panel.getByText('Far').closest('li') as HTMLElement);
    expect(far.getByText('\u2068Vanilla\u2069, Minecraft 1.21.1')).toBeInTheDocument();
    fireEvent.click(far.getByRole('button', { name: 'Import \u2068Far\u2069' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByLabelText('World')).toHaveValue('Far');
    expect(dialog.getByLabelText('World name')).toHaveValue('Far');
    expect(called(calls, 'worlds_importable')).toHaveLength(1);
    fireEvent.click(dialog.getByRole('button', { name: 'Import' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_import')[0]?.args).toEqual({
        payload: { instanceId: INSTANCE, save: 'Far', name: 'Far', description: '' },
      });
    });
  });

  it('leaves the single-player worlds out when there are none', async () => {
    setup({ worlds_importable: () => [] });
    await screen.findByText('Our base');
    await waitFor(() => {
      expect(
        screen.queryByRole('heading', { name: 'Your single-player worlds' }),
      ).not.toBeInTheDocument();
    });
  });

  it('hands the focus to the band when a room starts here, and to the title when it ends', async () => {
    setup();
    const row = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    const host = row.getByRole('button', { name: 'Open for friends' });
    host.focus();
    fireEvent.click(host);
    await act(async () => {
      await emit('worlds://state', {
        ...idle,
        preparing: { room: ROOM, stage: 'server', downloadedBytes: 10, totalBytes: 40 },
      });
    });
    const band = screen.getByRole('region', { name: 'World state' });
    expect(within(band).getByRole('status')).toHaveTextContent(
      'Setting up the world’s server and Java',
    );
    expect(within(band).getByRole('progressbar')).toHaveAttribute('max', '40');
    await waitFor(() => {
      expect(band).toHaveFocus();
    });
    await act(async () => {
      await emit('worlds://state', idle);
    });
    await waitFor(() => {
      expect(screen.getByRole('heading', { level: 2, name: 'Worlds with friends' })).toHaveFocus();
    });
  });

  it('lets a guest leave while the connection comes back', async () => {
    const { calls } = setup({
      worlds_state: () => ({
        ...idle,
        guest: {
          room: OTHER,
          connected: false,
          refused: null,
          path: null,
          reconnecting: true,
          gaveUp: false,
        },
      }),
    });
    const band = within(await screen.findByRole('region', { name: 'World state' }));
    // Nothing to play until it is back.
    expect(band.queryByRole('button', { name: 'Play' })).toBeNull();
    fireEvent.click(band.getByRole('button', { name: 'Leave world' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_disconnect')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_instance')).toHaveLength(0);
    // One way out, not one in the row too.
    expect(screen.getAllByRole('button', { name: 'Leave world' })).toHaveLength(1);
  });

  it('lets a guest leave while Play still gets the mods ready', async () => {
    const { calls } = setup({
      worlds_state: () => guestIn(OTHER),
      worlds_instance: () => new Promise(() => undefined),
    });
    const band = within(await screen.findByRole('region', { name: 'World state' }));
    fireEvent.click(await band.findByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(band.getByRole('button', { name: 'Play' })).toHaveAttribute('aria-disabled', 'true');
    });
    const leave = band.getByRole('button', { name: 'Leave world' });
    expect(leave).not.toHaveAttribute('aria-disabled');
    fireEvent.click(leave);
    await waitFor(() => {
      expect(called(calls, 'worlds_disconnect')).toHaveLength(1);
    });
  });

  it('hands the focus to the mods question, and forgets it when another room is played', async () => {
    setup({
      worlds_state: () => guestIn(OTHER),
      worlds_instance: () => ({ instanceId: 'inst-2', ready: false, consent: asked }),
    });
    const band = within(await screen.findByRole('region', { name: 'World state' }));
    const play = await band.findByRole('button', { name: 'Play' });
    play.focus();
    fireEvent.click(play);
    const accept = await band.findByRole('button', { name: 'Install mods' });
    await waitFor(() => {
      expect(accept).toHaveFocus();
    });
    expect(accept).toHaveAccessibleDescription(/^This room uses 3 mods 2 mods are new/);
    expect(play).toHaveAttribute('aria-disabled', 'true');

    await act(async () => {
      await emit('worlds://state', idle);
    });
    await act(async () => {
      await emit('worlds://state', guestIn(ROOM));
    });
    const next = within(screen.getByRole('region', { name: 'World state' }));
    expect(next.queryByText('This room uses 3 mods')).toBeNull();
    expect(next.getByRole('button', { name: 'Play' })).not.toHaveAttribute('aria-disabled');
  });

  it('keeps what Play waits for when the room page opens', async () => {
    let answer: (value: unknown) => void = () => undefined;
    const { calls } = setup({
      worlds_state: () => guestIn(OTHER),
      worlds_instance: () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    });
    const band = within(await screen.findByRole('region', { name: 'World state' }));
    fireEvent.click(await band.findByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_instance')).toHaveLength(1);
    });
    const row = within(screen.getByText('Friend world').closest('li') as HTMLElement);
    fireEvent.click(row.getByRole('button', { name: 'Details' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_room')).toHaveLength(1);
    });
    await act(async () => {
      answer({ instanceId: 'inst-2', ready: false, consent: asked });
      await Promise.resolve();
    });
    const still = within(screen.getByRole('region', { name: 'World state' }));
    expect(await still.findByText('This room uses 3 mods')).toBeInTheDocument();
  });

  it('hands the focus to Open for friends once the EULA is accepted', async () => {
    const { calls } = setup({
      worlds_local: () => [{ ...local, eulaAccepted: false }],
      worlds_accept_eula: () => ({ ...local, eulaAccepted: true }),
    });
    const row = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    const accept = await row.findByRole('button', { name: 'Accept EULA' });
    accept.focus();
    fireEvent.click(accept);
    await waitFor(() => {
      expect(row.getByRole('button', { name: 'Open for friends' })).toHaveFocus();
    });
    expect(called(calls, 'worlds_accept_eula')[0]?.args).toEqual({ world: WORLD });
  });

  it('restores a backup after naming its date, and exports the world', async () => {
    const backup = {
      id: '44444444-4444-4444-8444-444444444444',
      instanceId: WORLD,
      instanceName: 'Our base',
      versionLabel: 'Minecraft 1.21.1',
      versionId: '1.21.1',
      scope: { kind: 'world', name: 'world' },
      reason: 'after_play',
      createdAt: '2026-10-19T12:00:00Z',
      fileCount: 12,
      totalBytes: 2048,
      newBytes: 1024,
    };
    const { calls } = setup({
      worlds_local: () => [{ ...local, played: true }],
      worlds_backups: () => [backup],
      worlds_export: () => ({ saved: true, fileName: 'Our base.zip' }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const list = within(await screen.findByRole('list', { name: 'Backups of this world' }));
    expect(list.getByText(/After playing/)).toBeInTheDocument();
    fireEvent.click(list.getByRole('button', { name: 'Restore' }));
    const dialog = within(screen.getByRole('alertdialog', { name: 'Our base' }));
    const date = new Date(backup.createdAt).toLocaleString('en');
    expect(
      dialog.getByText((text) => text.includes(`Replace Our base with the backup from ${date}`)),
    ).toBeInTheDocument();
    fireEvent.click(dialog.getByRole('button', { name: 'Restore' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_restore')[0]?.args).toEqual({ world: WORLD, backup: backup.id });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Export as ZIP' }));
    expect(await screen.findByText('Saved as Our base.zip.')).toBeInTheDocument();
    expect(called(calls, 'worlds_export')[0]?.args).toEqual({
      world: WORLD,
      title: 'Export world',
      share: false,
    });
  });

  it('updates the mods of a world after showing what changes and asking for changed settings', async () => {
    const source = 'b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c';
    const fabric = { kind: 'fabric', version: '0.17.2' };
    const { calls } = setup({
      worlds_local: () => [
        { ...local, played: true, loader: fabric, mods: 2, generation: 1, source },
      ],
      worlds_backups: () => [],
      worlds_world_mods: () => [
        { name: 'Create', version: '6.0', projectId: null, side: 'both' },
        { name: 'Fabric API', version: '0.110.5', projectId: 'P7dR8mSH', side: 'both' },
        { name: 'ledger', version: null, projectId: null, side: 'server' },
        { name: 'Lithium', version: '0.14.3', projectId: null, side: 'both' },
        { name: 'Sodium', version: '0.6.6', projectId: 'AANobbMI', side: 'client' },
        { name: '', version: '1', projectId: null, side: 'both' },
        { name: 'sodium-fabric-0.6.6', version: '0.6.6', projectId: null, side: 'client' },
        { name: 'Zoomify', version: '2.14', projectId: null, side: 'client' },
      ],
      worlds_mod_sources: () => ({
        fit: [
          { instanceId: source, name: 'Fabric pack', minecraft: '1.21.1', loader: fabric, mods: 3 },
          {
            instanceId: 'c8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
            name: 'Older pack',
            minecraft: '1.20.1',
            loader: fabric,
            mods: 2,
          },
        ],
        unfit: [],
      }),
      worlds_update_preview: () => ({
        fingerprint: 'f'.repeat(64),
        generation: 1,
        next: 2,
        loader: fabric,
        loaderChanged: false,
        added: [{ name: 'sodium.jar', side: 'client' }],
        removed: [{ name: 'ledger.jar', side: 'server' }],
        updated: [{ name: 'fabric-api-2.jar', side: 'both', from: 'fabric-api-1.jar' }],
        settings: 1,
        conflicts: [
          {
            path: 'config/spawn.json',
            base: { text: '{"spawn":1}', bytes: 11, truncated: false },
            mine: { text: '{"spawn":7}', bytes: 11, truncated: false },
            theirs: { text: '{"spawn":2}', bytes: 11, truncated: false },
          },
        ],
        same: false,
      }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    expect(await screen.findByText('Mod set no. 1, 2 mods.')).toBeInTheDocument();
    expect(
      await screen.findByText('From the installation “\u2068Fabric pack\u2069”.'),
    ).toBeInTheDocument();
    // The first mods by name and version, the rest on request; one without a name is left
    // out, a version already in the name is not said twice, a server's own mod says so.
    const named = await screen.findByText('Create');
    const tags = within(named.closest('ul') as HTMLElement);
    expect(tags.getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'Create 6.0',
      'Fabric API 0.110.5',
      'ledger · server only',
      'Lithium 0.14.3',
    ]);
    const more = screen.getByRole('button', { name: 'and 3 more' });
    expect(more).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(more);
    expect(tags.getAllByRole('listitem')).toHaveLength(7);
    expect(tags.getAllByRole('listitem')[5]).toHaveTextContent(/^sodium-fabric-0\.6\.6$/);
    expect(more).toHaveTextContent('Show fewer');
    expect(more).toHaveAttribute('aria-expanded', 'true');
    expect(called(calls, 'worlds_world_mods')[0]?.args).toEqual({ world: WORLD });
    // The update tools are folded until asked for.
    expect(screen.queryByLabelText('From the installation')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Update mods' }));
    const from = screen.getByLabelText('From the installation');
    await within(from).findByText('Fabric pack');
    expect(within(from).queryByText('Older pack')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show changes' }));
    expect(await screen.findByText('sodium.jar')).toBeInTheDocument();
    expect(screen.getByText('fabric-api-2.jar, was fabric-api-1.jar')).toBeInTheDocument();
    expect(
      screen.getByText(/1 setting you haven’t changed will get its value/),
    ).toBeInTheDocument();
    expect(screen.getByText('{"spawn":7}')).toBeInTheDocument();
    expect(called(calls, 'worlds_update_preview')[0]?.args).toEqual({
      world: WORLD,
      instanceId: source,
    });
    const update = screen.getByRole('button', { name: 'Update world' });
    expect(update).toBeDisabled();
    fireEvent.click(screen.getByLabelText('Use new'));
    fireEvent.click(update);
    expect(await screen.findByText(/The world now has mod set no\. 2/)).toBeInTheDocument();
    expect(called(calls, 'worlds_update')[0]?.args.payload).toEqual({
      room: ROOM,
      world: WORLD,
      instanceId: source,
      fingerprint: 'f'.repeat(64),
      choices: { 'config/spawn.json': 'theirs' },
    });
    expect(called(calls, 'worlds_stop_hosting')).toHaveLength(0);
    // The update gets the room ready: once it is done, the world and its mods are read again.
    const reads = called(calls, 'worlds_local').length;
    await act(async () => {
      await emit('worlds://state', {
        ...idle,
        preparing: { room: ROOM, stage: 'server', downloadedBytes: 0, totalBytes: 0 },
      });
    });
    await act(async () => {
      await emit('worlds://state', idle);
    });
    await waitFor(() => {
      expect(called(calls, 'worlds_world_mods')).toHaveLength(2);
    });
    expect(called(calls, 'worlds_local').length).toBeGreaterThan(reads);
  });

  it('says the new mods did not start on the copy and the world stayed as it was', async () => {
    const fabric = { kind: 'fabric', version: '0.17.2' };
    setup({
      worlds_local: () => [{ ...local, played: true, loader: fabric, mods: 1, generation: 1 }],
      worlds_backups: () => [],
      worlds_mod_sources: () => ({
        fit: [
          {
            instanceId: 'b8f5d6a2-1c3e-4f5a-9b7c-2d4e6f8a0b1c',
            name: 'Pack',
            minecraft: '1.21.1',
            loader: fabric,
            mods: 1,
          },
        ],
        unfit: [],
      }),
      worlds_update_preview: () => ({
        fingerprint: 'a'.repeat(64),
        generation: 1,
        next: 2,
        loader: fabric,
        loaderChanged: false,
        added: [{ name: 'broken.jar', side: 'both' }],
        removed: [],
        updated: [],
        settings: 0,
        conflicts: [],
        same: false,
      }),
      worlds_update: () => {
        throw Object.assign(new Error('The world server stopped while starting.'), {
          code: 'GAME_EXITED_WITH_ERROR',
          retryable: false,
          diagnosticId: 'd-2',
          safeDetails: { worldsTrialFailed: true },
        });
      },
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Update mods' }));
    await screen.findByRole('option', { name: 'Pack' });
    fireEvent.click(screen.getByRole('button', { name: 'Show changes' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Update world' }));
    expect(
      await screen.findByText(
        /The new mods didn’t start on a copy of the world, so your world hasn’t/,
      ),
    ).toBeInTheDocument();
  });

  it('keeps the focus on Back up now while the backup it started runs', async () => {
    const { calls } = setup({
      worlds_local: () => [{ ...local, played: true }],
      worlds_backups: () => [],
      worlds_back_up: () => new Promise(() => undefined),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const backUp = await screen.findByRole('button', { name: 'Back up now' });
    backUp.focus();
    fireEvent.click(backUp);
    await act(async () => {
      await emit('worlds://state', { ...idle, maintenance: true });
    });
    expect(backUp).not.toBeDisabled();
    expect(backUp).toHaveAttribute('aria-disabled', 'true');
    expect(screen.getByRole('button', { name: 'Export as ZIP' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    expect(screen.getByText('Working…')).toBeInTheDocument();
    fireEvent.click(backUp);
    expect(called(calls, 'worlds_back_up')).toHaveLength(1);
  });

  it('waits with backups while the world is open', async () => {
    setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'ready',
          players: [],
          ended: null,
          reopening: false,
          clean: null,
        },
      }),
      worlds_local: () => [{ ...local, played: true }],
      worlds_backups: () => [],
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    expect(await screen.findByText(/Close the world to back it up/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Back up now' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Export as ZIP' })).toBeDisabled();
  });

  it('says what worlds with friends are while there is no room, with Create and Join once', async () => {
    setup({ worlds_rooms: () => [] });
    const hero = within(
      await screen.findByRole('region', { name: /^Play in the same world as your friends/ }),
    );
    expect(hero.getByText(/The world runs on your computer/)).toBeVisible();
    expect(screen.queryByRole('region', { name: /Rooms/ })).toBeNull();
    const steps = within(screen.getByRole('list', { name: 'How it works' }));
    expect(steps.getAllByRole('listitem').map((step) => step.textContent)).toEqual([
      expect.stringMatching(/^1\. Create a world/),
      expect.stringMatching(/^2\. Invite friends/),
      expect.stringMatching(/^3\. Play together/),
    ]);
    // Only the welcome's Create and Join: the head keeps the rest.
    expect(screen.getAllByRole('button', { name: 'Create a world' })).toHaveLength(1);
    expect(screen.getAllByRole('button', { name: 'Join with code' })).toHaveLength(1);
    fireEvent.click(hero.getByRole('button', { name: 'Create a world' }));
    expect(await screen.findByRole('dialog')).toBeVisible();
  });

  it('keeps the rooms in place of the welcome once there is one, or when they failed', async () => {
    setup();
    await screen.findByText('Our base');
    expect(
      screen.queryByRole('region', { name: /^Play in the same world as your friends/ }),
    ).toBeNull();
    cleanup();
    setup({
      worlds_rooms: () => {
        throw problem('network');
      },
    });
    expect(await screen.findByRole('region', { name: /Rooms/ })).toBeVisible();
    expect(
      screen.queryByRole('region', { name: /^Play in the same world as your friends/ }),
    ).toBeNull();
  });

  it('shows a save’s own icon only as the PNG the core made', async () => {
    const png = 'data:image/png;base64,iVBORw0KGgo=';
    setup({
      worlds_importable: () => [
        {
          instanceId: '33333333-3333-4333-8333-333333333333',
          instanceName: 'Vanilla',
          minecraft: '1.21.1',
          loader: null,
          saves: ['Home', 'Script', 'Svg', 'None'],
          sizes: [null, null, null, null],
          icons: [png, 'javascript:alert(1)', 'data:image/svg+xml;base64,PHN2Zz4=', null],
        },
      ],
    });
    const panel = within(await screen.findByRole('region', { name: 'Your single-player worlds' }));
    const icon = (name: string) =>
      (panel.getByText(name).closest('li') as HTMLElement).querySelector('img');
    await panel.findByText('Home');
    expect(icon('Home')).toHaveAttribute('src', png);
    expect(icon('Home')).toHaveAttribute('alt', '');
    expect(icon('Script')).toBeNull();
    expect(icon('Svg')).toBeNull();
    expect(icon('None')).toBeNull();
  });

  it('lists the friends online, in a world first, and opens a chat with one', async () => {
    const asked = vi.fn();
    const stop = onShowChat(asked);
    const person = (id: string, nick: string, online: boolean, playing: string | null) => ({
      id,
      nick,
      at: 1,
      online,
      playing,
    });
    const { calls } = setup({
      friends_state: () => ({
        signedIn: true,
        connected: true,
        me: { id: ME, nick: 'Host_Player' },
        friends: [
          person('33333333-3333-4333-8333-333333333331', 'Anya', true, null),
          person('33333333-3333-4333-8333-333333333332', 'Gone', false, null),
          person('33333333-3333-4333-8333-333333333333', 'Lena', true, 'Minecraft 1.20.1'),
          person(FRIEND, 'Misha', true, '🌍 Island'),
        ],
        incoming: [],
        outgoing: [],
        blocked: [],
        rooms: [],
        unread: 0,
        visible: true,
        sanction: null,
        problem: null,
      }),
      friends_open_direct: () => 'chat-1',
    });
    const panel = within(await screen.findByRole('region', { name: /Friends online/ }));
    expect(
      panel.getAllByRole('listitem').map((card) => card.querySelector('bdi')?.textContent),
    ).toEqual(['Misha', 'Lena', 'Anya']);
    expect(panel.getByText(/Island/)).toBeVisible();
    fireEvent.click(panel.getByRole('button', { name: 'Message Misha' }));
    await waitFor(() => {
      expect(asked).toHaveBeenCalledWith('chat-1');
    });
    expect(called(calls, 'friends_open_direct')[0]?.args).toEqual({ id: FRIEND });
    stop();
  });

  it('shows no friends panel while no friend is online', async () => {
    setup();
    await screen.findByText('Our base');
    expect(screen.queryByRole('region', { name: /Friends online/ })).toBeNull();
  });
  it('draws each save from above once, and shows only the PNG the core made', async () => {
    forgetMaps();
    const map = 'data:image/png;base64,iVBORw0KGgoMAP=';
    const instance = '44444444-4444-4444-8444-444444444444';
    const { calls } = setup({
      worlds_importable: () => [
        {
          instanceId: instance,
          instanceName: 'Vanilla',
          minecraft: '1.21.1',
          loader: null,
          saves: ['Drawn', 'Empty', 'Junk', 'Broken'],
          sizes: [null, null, null, null],
          icons: ['data:image/png;base64,iVBORw0KGgo=', null, null, null],
        },
      ],
      worlds_map: (args) => {
        const of = args.of as { save: string };
        if (of.save === 'Broken') throw problem('unavailable');
        return { Drawn: map, Empty: null, Junk: 'data:image/svg+xml;base64,PHN2Zz4=' }[of.save];
      },
    });
    const panel = within(await screen.findByRole('region', { name: 'Your single-player worlds' }));
    const drawn = await panel.findByRole('img', { name: 'Top-down map of \u2068Drawn\u2069' });
    expect(drawn).toHaveAttribute('src', map);
    // The save's own icon stays on its map.
    const tile = (name: string) => panel.getByText(name).closest('li') as HTMLElement;
    expect(tile('Drawn').querySelectorAll('img')).toHaveLength(2);
    await waitFor(() => {
      expect(called(calls, 'worlds_map')).toHaveLength(4);
    });
    for (const name of ['Empty', 'Junk', 'Broken']) {
      expect(tile(name).querySelector('img')).toBeNull();
    }
    expect(called(calls, 'worlds_map')[0]?.args).toEqual({
      of: { kind: 'save', instanceId: instance, save: 'Drawn' },
    });
    // Refresh reads the saves again, not their maps.
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_importable')).toHaveLength(2);
    });
    expect(called(calls, 'worlds_map')).toHaveLength(4);
  });

  it('tells what happened lately in the rooms, newest first, and nothing it cannot tell', async () => {
    const event = (kind: string, at: number, nick: string | null, room = ROOM) => ({
      room,
      kind,
      at,
      nick,
    });
    setup({
      worlds_activity: () => [
        event('opened', 1_760_000_100, null),
        event('came', 1_760_000_300, 'Guest_One', OTHER),
        event('joined', 1_760_000_050, 'Guest_One'),
        event('deleted', 1_760_000_400, null),
        event('came', 1_760_000_500, '<img src=x>'),
        event('went', -5, 'Guest_One'),
        event('came', 1_760_000_600, 'Guest_One', 'no-such-room'),
      ],
    });
    const feed = within(await screen.findByRole('region', { name: 'What’s new' }));
    const items = await feed.findAllByRole('listitem');
    expect(items.map((item) => item.querySelector('span > span')?.textContent)).toEqual([
      '\u2068Guest_One\u2069 joined the world “\u2068Friend world\u2069”',
      'World “\u2068Our base\u2069” was opened',
      '\u2068Guest_One\u2069 joined “\u2068Our base\u2069”',
    ]);
    expect(items[0]?.querySelector('time')).toHaveAttribute(
      'dateTime',
      new Date(1_760_000_300_000).toISOString(),
    );
    expect(document.body.innerHTML).not.toContain('<img src=x>');
  });

  it('tells of advancements made in a world, in the player’s language', async () => {
    const made = (kind: string, at: number, nick: string | null, title?: string) => ({
      room: ROOM,
      kind,
      at,
      nick,
      advancement: 'minecraft:story/mine_diamond',
      ...(title === undefined ? {} : { title }),
    });
    const { calls } = setup({
      worlds_activity: () => [
        made('advancement', 1_760_000_300, 'Guest_One', 'Diamonds!'),
        made('challenge', 1_760_000_200, 'Guest_One', 'Monsters Hunted'),
        made('goal', 1_760_000_100, 'Guest_One'),
        made('goal', 1_760_000_100, null, 'Nobody'),
      ],
    });
    const feed = within(await screen.findByRole('region', { name: 'What’s new' }));
    const items = await feed.findAllByRole('listitem');
    expect(items.map((item) => item.querySelector('span > span')?.textContent)).toEqual([
      '\u2068Guest_One\u2069 earned the advancement “\u2068Diamonds!\u2069” in “\u2068Our base\u2069”',
      '\u2068Guest_One\u2069 completed the challenge “\u2068Monsters Hunted\u2069” in “\u2068Our base\u2069”',
    ]);
    expect(called(calls, 'worlds_activity')[0]?.args).toMatchObject({ language: 'en' });
  });

  it('tells of quests done in a world, by title or by count', async () => {
    const done = (kind: string, at: number, nick: string | null, title: string) => ({
      room: ROOM,
      kind,
      at,
      nick,
      title,
    });
    setup({
      worlds_activity: () => [
        done('quests', 1_760_000_400, 'Guest_One', '4'),
        done('quest', 1_760_000_300, 'Guest_One', 'Getting Wood'),
        done('quests', 1_760_000_200, 'Guest_One', '1'),
        done('quests', 1_760_000_150, 'Guest_One', 'many'),
        done('quests', 1_760_000_140, 'Guest_One', '0'),
        done('quest', 1_760_000_130, null, 'Nobody'),
        done('quest', 1_760_000_120, 'Guest_One', ''),
      ],
    });
    const feed = within(await screen.findByRole('region', { name: 'What’s new' }));
    const items = await feed.findAllByRole('listitem');
    expect(items.map((item) => item.querySelector('span > span')?.textContent)).toEqual([
      '\u2068Guest_One\u2069 finished 4 quests in “\u2068Our base\u2069”',
      '\u2068Guest_One\u2069 finished the quest “\u2068Getting Wood\u2069” in “\u2068Our base\u2069”',
      '\u2068Guest_One\u2069 finished 1 quest in “\u2068Our base\u2069”',
    ]);
  });

  it('shows no feed when worlds.lapi.sh cannot tell it, or while there is no room', async () => {
    setup({
      worlds_activity: () => {
        throw problem('not_found');
      },
    });
    await screen.findByText('Our base');
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'What’s new' })).toBeNull();
    });
    cleanup();
    const { calls } = setup({ worlds_rooms: () => [], worlds_activity: () => [] });
    await screen.findByRole('heading', { name: /^Play in the same world as your friends/ });
    expect(screen.queryByRole('region', { name: 'What’s new' })).toBeNull();
    expect(called(calls, 'worlds_activity')).toHaveLength(0);
  });

  it('shows a room’s own feed and its world from above on its page', async () => {
    forgetMaps();
    const map = 'data:image/png;base64,iVBORw0KGgoROOM=';
    const { calls } = setup({
      worlds_local: () => [{ ...local, played: true }],
      worlds_activity: () => [{ room: ROOM, kind: 'joined', at: 1_760_000_050, nick: 'Guest_One' }],
      worlds_map: () => map,
    });
    fireEvent.click(
      within((await screen.findByText('Our base')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    expect(
      await screen.findByRole('img', {
        name: 'Top-down map of \u2068Our base\u2069',
      }),
    ).toHaveAttribute('src', map);
    const feed = within(await screen.findByRole('region', { name: 'What’s new' }));
    expect(
      await feed.findByText('\u2068Guest_One\u2069 joined “\u2068Our base\u2069”'),
    ).toBeVisible();
    expect(called(calls, 'worlds_activity').at(-1)?.args).toEqual({ room: ROOM, language: 'en' });
    expect(called(calls, 'worlds_map').at(-1)?.args).toEqual({
      of: { kind: 'world', world: WORLD },
    });
  });

  /** The page of the player's own room, from the list. */
  async function openMine() {
    fireEvent.click(
      within((await screen.findByText('Our base')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    return within(await screen.findByRole('region', { name: 'Room settings' }));
  }

  it('renames a room and changes its server from the room settings', async () => {
    const { calls } = setup({
      // Non-preset player limit stays selectable in the dropdown.
      worlds_local: () => [{ ...local, settings: { ...local.settings, maxPlayers: 18 } }],
      worlds_update_room: () => ({ ...mine, name: 'New base', revision: 2 }),
      worlds_change_settings: (args) => ({
        ...local,
        settings: { ...local.settings, ...(args.change as object) },
      }),
    });
    const manage = await openMine();
    expect(manage.getByText('Survival · Normal · PvP on · Max players: 18')).toBeInTheDocument();

    fireEvent.click(manage.getByRole('button', { name: 'Change name and description' }));
    let dialog = within(screen.getByRole('dialog'));
    fireEvent.change(dialog.getByLabelText('World name'), { target: { value: ' New base ' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_update_room')[0]?.args).toEqual({
        room: ROOM,
        revision: 1,
        name: 'New base',
        description: 'Built together',
      });
    });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    fireEvent.click(manage.getByRole('button', { name: 'Change server settings' }));
    dialog = within(screen.getByRole('dialog'));
    // A world made with 18 keeps 18 among the choices.
    expect(
      within(dialog.getByLabelText('Max players'))
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['2', '3', '4', '5', '6', '7', '8', '9', '10', '12', '15', '18', '20']);
    expect(dialog.getByLabelText('Max players')).toHaveValue('18');
    fireEvent.change(dialog.getByLabelText('Difficulty'), { target: { value: 'hard' } });
    fireEvent.change(dialog.getByLabelText('Max players'), { target: { value: '4' } });
    fireEvent.click(dialog.getByLabelText('Players can hurt each other'));
    fireEvent.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_change_settings')[0]?.args).toEqual({
        world: WORLD,
        change: {
          difficulty: 'hard',
          gameMode: 'survival',
          pvp: false,
          maxPlayers: 4,
          keepOpen: false,
          sandbox: false,
        },
      });
    });
    expect(
      await manage.findByText('Survival · Hard · PvP off · Max players: 4'),
    ).toBeInTheDocument();
  });

  it('lets the owner choose who may use commands in the game, by account', async () => {
    let kept: unknown = undefined;
    const { calls } = setup({
      worlds_set_commands: (args) => {
        kept = args.commands;
        return { ...local, settings: { ...local.settings, commands: args.commands } };
      },
    });
    const manage = await openMine();
    const modes = manage.getByRole('radiogroup', { name: 'In-game commands' });
    expect(within(modes).getByRole('radio', { name: 'Nobody' })).toBeChecked();
    // What each choice means opens from its "?".
    fireEvent.click(manage.getByRole('button', { name: 'Help: In-game commands' }));
    expect(screen.getByRole('tooltip')).toHaveTextContent(
      'Nobody can use commands in the game. The server console still works.',
    );
    expect(manage.queryByRole('group', { name: 'Friends with commands' })).toBeNull();

    fireEvent.click(within(modes).getByRole('radio', { name: 'Me and friends' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_set_commands')[0]?.args).toEqual({
        world: WORLD,
        commands: { mode: 'friends' },
      });
    });
    const friends = within(await manage.findByRole('group', { name: 'Friends with commands' }));
    // The owner is not among them.
    expect(friends.getAllByRole('checkbox').map((c) => c.closest('label')?.textContent)).toEqual([
      'Guest_One',
    ]);
    fireEvent.click(friends.getByRole('checkbox', { name: 'Guest_One' }));
    await waitFor(() => {
      expect(kept).toEqual({ mode: 'friends', friends: [FRIEND] });
    });
    expect(friends.getByRole('checkbox', { name: 'Guest_One' })).toBeChecked();

    // Back to only the owner: the choice is kept for later, the list hides.
    fireEvent.click(within(modes).getByRole('radio', { name: 'Only me' }));
    await waitFor(() => {
      expect(kept).toEqual({ mode: 'owner', friends: [FRIEND] });
    });
    expect(manage.queryByRole('group', { name: 'Friends with commands' })).toBeNull();
    expect(screen.getByRole('tooltip')).toHaveTextContent('You can use any command in the game.');
  });

  it('drops the choice of someone who left the room when it saves', async () => {
    const { calls } = setup({
      worlds_local: () => [
        {
          ...local,
          settings: {
            ...local.settings,
            commands: { mode: 'friends', friends: ['left-9', FRIEND] },
          },
        },
      ],
      worlds_set_commands: (args) => ({
        ...local,
        settings: { ...local.settings, commands: args.commands },
      }),
    });
    const manage = await openMine();
    const friends = within(await manage.findByRole('group', { name: 'Friends with commands' }));
    fireEvent.click(friends.getByRole('checkbox', { name: 'Guest_One' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_set_commands')[0]?.args).toEqual({
        world: WORLD,
        commands: { mode: 'friends' },
      });
    });
  });

  it('keeps a world open at once from the room settings, with its other settings as they are', async () => {
    const { calls } = setup({
      worlds_change_settings: (args) => ({
        ...local,
        settings: { ...local.settings, ...(args.change as object) },
      }),
    });
    const manage = await openMine();
    const keep = manage.getByRole('switch', { name: 'Keep the world open' });
    expect(keep).not.toBeChecked();
    expect(keep).toHaveAccessibleDescription('Friends can join while this computer is on.');
    fireEvent.click(keep);
    await waitFor(() => {
      expect(called(calls, 'worlds_change_settings')[0]?.args).toEqual({
        world: WORLD,
        change: {
          difficulty: local.settings.difficulty,
          gameMode: local.settings.gameMode,
          pvp: local.settings.pvp,
          maxPlayers: local.settings.maxPlayers,
          keepOpen: true,
          sandbox: false,
        },
      });
    });
    await waitFor(() => {
      expect(manage.getByRole('switch', { name: 'Keep the world open' })).toBeChecked();
    });
  });

  it('never claims a sandbox this computer cannot give a world’s server', async () => {
    setup({ worlds_local: () => [{ ...local, sandboxSupport: 'none' }] });
    let manage = await openMine();
    const sandbox = manage.getByRole('switch', { name: 'Sandbox' });
    expect(sandbox).toBeDisabled();
    expect(sandbox).toHaveAccessibleDescription(
      'Not supported on this computer. The server starts as usual.',
    );
    cleanup();
    // A phone has no sandbox to switch.
    setup({ worlds_local: () => [{ ...local, sandboxSupport: null }] });
    manage = await openMine();
    expect(manage.queryByRole('switch', { name: 'Sandbox' })).toBeNull();
  });

  it('turns the sandbox on for the world’s server, after saying what it does the first time', async () => {
    const { calls } = setup({
      worlds_change_settings: (args) => ({
        ...local,
        settings: { ...local.settings, ...(args.change as object) },
      }),
    });
    const manage = await openMine();
    const sandbox = manage.getByRole('switch', { name: 'Sandbox' });
    expect(sandbox).not.toBeChecked();
    fireEvent.click(sandbox);
    // Nothing is saved before the player agrees.
    const dialog = within(await screen.findByRole('dialog', { name: 'Turn on the sandbox?' }));
    expect(dialog.getByText('Your server runs as usual')).toBeInTheDocument();
    expect(called(calls, 'worlds_change_settings')).toHaveLength(0);
    fireEvent.click(dialog.getByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(called(calls, 'worlds_change_settings')).toHaveLength(0);

    fireEvent.click(manage.getByRole('switch', { name: 'Sandbox' }));
    fireEvent.click(
      within(await screen.findByRole('dialog')).getByRole('button', { name: 'Turn on' }),
    );
    await waitFor(() => {
      expect(called(calls, 'worlds_change_settings')[0]?.args).toEqual({
        world: WORLD,
        change: {
          difficulty: local.settings.difficulty,
          gameMode: local.settings.gameMode,
          pvp: local.settings.pvp,
          maxPlayers: local.settings.maxPlayers,
          keepOpen: false,
          sandbox: true,
        },
      });
    });
    expect(
      called(calls, 'set_app_settings').map(
        (c) => (c.args as { request: { payload: unknown } }).request.payload,
      ),
    ).toContainEqual({ onboarding: { hintSeen: 'sandbox' } });
    await waitFor(() => {
      expect(manage.getByRole('switch', { name: 'Sandbox' })).toBeChecked();
    });
  });

  it('shows each member’s quests count in the members, when the room has a book', async () => {
    const chapter = {
      id: 'A',
      title: 'Welcome',
      icon: null,
      done: 3,
      total: 9,
      quests: [],
      images: [],
    };
    setup({
      worlds_room_quests: () => ({
        players: [
          { nick: 'Host_Player', done: 3, team: 't1', shown: true },
          { nick: 'Guest_One', done: null, team: null, shown: false },
        ],
        quests: {
          done: 3,
          total: 9,
          played: true,
          icons: {},
          look: null,
          pictures: {},
          next: [],
          chapters: [chapter],
        },
      }),
    });
    await openMine();
    const members = within(await screen.findByRole('region', { name: 'Members 2' }));
    const host = within(members.getByText('Host_Player').closest('li') as HTMLElement);
    expect(await host.findByText('Quests: 3 of 9')).toBeInTheDocument();
    const guest = within(members.getByText('Guest_One').closest('li') as HTMLElement);
    expect(guest.queryByText(/^Quests:/)).toBeNull();
  });

  it('keeps a room’s quests to the host from the room settings, and shows them again', async () => {
    const { calls } = setup({ worlds_share_quests: () => null });
    const manage = await openMine();
    const share = manage.getByRole('switch', { name: 'Show quests to members' });
    expect(share).toBeChecked();
    fireEvent.click(share);
    await waitFor(() => {
      expect(called(calls, 'worlds_share_quests')[0]?.args).toEqual({ room: ROOM, shared: false });
    });
    await waitFor(() => {
      expect(manage.getByRole('switch', { name: 'Show quests to members' })).not.toBeChecked();
    });
    fireEvent.click(manage.getByRole('switch', { name: 'Show quests to members' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_share_quests')[1]?.args).toEqual({ room: ROOM, shared: true });
    });
  });

  it('opens the console only while the world runs here, and never deletes an open room', async () => {
    const hosting: WorldsState = {
      ...idle,
      hosting: {
        room: ROOM,
        world: WORLD,
        phase: 'ready',
        players: [],
        paths: {},
        pings: {},
        betterHost: null,
        ended: null,
        reopening: false,
        clean: null,
        health: null,
      },
    };
    const { calls } = setup({
      worlds_state: () => hosting,
      worlds_console: () => ({
        lines: [
          { n: 1, text: '[Server thread/INFO]: Done (3.2s)!' },
          { n: 2, text: '<Guest_One> hi' },
        ],
        last: 2,
      }),
      worlds_console_send: () => null,
    });
    const manage = await openMine();
    // Delete cannot act while the world is open, and says why when pressed.
    const del = manage.getByRole('button', { name: 'Delete' });
    expect(del).toHaveAttribute('aria-disabled', 'true');
    expect(screen.queryByText('Close the world first.')).toBeNull();
    fireEvent.click(del);
    expect(screen.getByRole('tooltip')).toHaveTextContent('Close the world first.');
    expect(del).toHaveAccessibleDescription('Close the world first.');
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(del);
    expect(screen.queryByRole('tooltip')).toBeNull();
    fireEvent.click(manage.getByRole('button', { name: 'Open console' }));
    const dialog = within(screen.getByRole('dialog', { name: 'Server console' }));
    const log = dialog.getByRole('list', { name: 'Server output' });
    expect(await within(log).findByText('<Guest_One> hi')).toBeInTheDocument();
    expect(called(calls, 'worlds_console')[0]?.args).toEqual({ room: ROOM, after: 0 });
    const command = dialog.getByLabelText('Command');
    fireEvent.change(command, { target: { value: 'time set day' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Send' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_console_send')[0]?.args).toEqual({
        room: ROOM,
        command: 'time set day',
      });
    });
    await waitFor(() => {
      expect(command).toHaveValue('');
    });
  });

  it('deletes a closed room after asking, keeps its world as a ZIP, and goes back to the list', async () => {
    let gone = false;
    const { calls } = setup({
      worlds_rooms: () => (gone ? [theirs] : [mine, theirs]),
      worlds_delete_room: () => {
        gone = true;
        return { kept: 'Our base 2026-10-26.zip' };
      },
      worlds_open_deleted: () => null,
    });
    const manage = await openMine();
    // Closed here: no console yet.
    expect(manage.getByRole('button', { name: 'Open console' })).toBeDisabled();
    fireEvent.click(manage.getByRole('button', { name: 'Delete' }));
    const dialog = within(screen.getByRole('dialog', { name: 'Delete the room' }));
    expect(
      dialog.getByText(/”\? Members will lose access to it and invites will stop working\./),
    ).toBeInTheDocument();
    // The safe answer has the focus.
    expect(dialog.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    fireEvent.click(dialog.getByRole('button', { name: 'Delete the room' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_delete_room')).toEqual([
        { cmd: 'worlds_delete_room', args: { room: ROOM } },
      ]);
    });
    // Where the world went, before the list.
    const deleted = within(await screen.findByRole('dialog', { name: 'Room deleted' }));
    expect(deleted.getByText(/Our base 2026-10-26\.zip/)).toBeInTheDocument();
    fireEvent.click(deleted.getByRole('button', { name: 'Open the folder' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_open_deleted')).toHaveLength(1);
    });
    expect(screen.queryByRole('heading', { level: 2, name: 'Worlds with friends' })).toBeNull();
    fireEvent.click(deleted.getByRole('button', { name: 'Done' }));
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Worlds with friends' }),
    ).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByText('Our base')).toBeNull();
    });
  });

  it('goes straight back to the list when the deleted room had no world here', async () => {
    setup({
      worlds_delete_room: () => ({ kept: null }),
    });
    const manage = await openMine();
    fireEvent.click(manage.getByRole('button', { name: 'Delete' }));
    const dialog = within(screen.getByRole('dialog', { name: 'Delete the room' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Delete the room' }));
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Worlds with friends' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('dialog', { name: 'Room deleted' })).toBeNull();
  });

  it('tells a member who opens a closed world, when, and asks them in the chat', async () => {
    const closed = { ...theirs, hosting: false, online: 0 };
    const evening = (daysBack: number) => {
      const from = new Date();
      from.setDate(from.getDate() - daysBack);
      from.setHours(19, 0, 0, 0);
      const start = Math.floor(from.getTime() / 1000);
      return [
        { room: OTHER, kind: 'opened', at: start, nick: null },
        { room: OTHER, kind: 'closed', at: start + 3 * 3600, nick: null },
      ];
    };
    const { calls } = setup({
      worlds_rooms: () => [mine, closed],
      worlds_room: () => ({ room: closed, members: [] }),
      worlds_activity: () => [...evening(1), ...evening(3), ...evening(8)],
      friends_state: () => ({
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
      }),
      friends_open_direct: () => 'chat-1',
      friends_send: () => ({ id: 1, room: 'chat-1', sender: ME, body: '', created: 1 }),
    });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const card = within(
      await screen.findByRole('region', {
        name: 'The world is closed',
      }),
    );
    expect(card.getByText(/^Only .?Guest_One.? can open it$/)).toBeInTheDocument();
    await card.findByText(/^Usually open from 7:00\sPM to 10:00\sPM$/);
    const when = within(await screen.findByRole('region', { name: 'When people play' }));
    expect(when.getByText('Opened 3 times in the last 30 days')).toBeInTheDocument();
    expect(
      when.getByRole('img', { name: /^Hours played by day of the week: / }),
    ).toBeInTheDocument();
    fireEvent.click(card.getByRole('button', { name: 'Ask them to open it' }));
    await card.findByText(/^Request sent to your chat with .?Guest_One.?$/);
    expect(called(calls, 'friends_open_direct')[0]?.args.id).toBe(FRIEND);
    expect(called(calls, 'friends_send')[0]?.args).toMatchObject({
      room: 'chat-1',
      body: `🔓 world ${OTHER}`,
    });
    // Asked once: the button says so and sends nothing more.
    fireEvent.click(card.getByRole('button', { name: 'Ask them to open it' }));
    expect(called(calls, 'friends_send')).toHaveLength(1);
  });

  it('downloads a closed world’s game and last mods ahead, after the mods question, without playing', async () => {
    const sha256 = 'c'.repeat(64);
    const closed = {
      ...theirs,
      hosting: false,
      online: 0,
      pack: null,
      lastPack: { version: '33333333-3333-4333-8333-333333333333', sha256, mods: 3 },
    };
    let ready = false;
    const { calls } = setup({
      worlds_rooms: () => [mine, closed],
      worlds_room: () => ({ room: closed, members: [] }),
      worlds_instance: (args) =>
        // Once installed, the mods are on this computer and are not asked about again.
        args.accept === sha256 || ready
          ? { instanceId: 'inst-2', ready, consent: null }
          : {
              instanceId: 'inst-2',
              ready: false,
              consent: { sha256, mods: 3, newMods: 3, names: ['sodium.jar'], bytes: 1024 },
            },
      install_instance: () => ({ operationId: 'op-1', instanceId: 'inst-2' }),
    });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const panel = within(await screen.findByRole('region', { name: 'Get ready early' }));
    expect(panel.getByText('Minecraft 1.21.1 and 3 mods for this world')).toBeInTheDocument();
    fireEvent.click(panel.getByRole('button', { name: 'Download now' }));
    // The mods are asked about first, in the panel, as before Play.
    fireEvent.click(await panel.findByRole('button', { name: 'Install mods' }));
    await waitFor(() => {
      expect(called(calls, 'install_instance')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_instance')[1]?.args).toEqual({ room: OTHER, accept: sha256 });

    ready = true;
    fireEvent.click(await panel.findByRole('button', { name: 'Download now' }));
    expect(await panel.findByText(/^Everything’s downloaded/)).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: 'Download now' })).toBeNull();
    expect(called(calls, 'worlds_play')).toHaveLength(0);
  });

  it('shows the install of a closed world’s mods, and why it failed', async () => {
    const closed = { ...theirs, hosting: false, online: 0 };
    const failed = (operationId: string, message: string): OperationResult => ({
      operationId,
      instanceId: 'inst-2',
      kind: 'install',
      outcome: 'failed',
      error: { code: 'INVALID_INPUT', message, retryable: false, diagnosticId: 'd-1' },
      finishedAt: '2026-12-25T00:00:00Z',
      downloadedFiles: 0,
      networkBytes: 0,
      reusedFiles: 0,
    });
    const old = failed('op-0', 'An older failure.');
    const { calls, now } = setup(
      {
        worlds_rooms: () => [mine, closed],
        worlds_room: () => ({ room: closed, members: [] }),
        worlds_prepared: () => false,
      },
      true,
      {},
      [instanceFixture({ id: 'inst-2', worldRoom: OTHER })],
      { recentOperations: [old] },
    );
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const panel = within(await screen.findByRole('region', { name: 'Get ready early' }));
    // What failed before the page opened is not told again.
    expect(screen.queryByText('An older failure.')).toBeNull();
    const before = called(calls, 'worlds_prepared').length;

    now({
      recentOperations: [old],
      activeOperation: {
        operationId: 'op-1',
        instanceId: 'inst-2',
        kind: 'install',
      },
    });
    expect(panel.getByRole('progressbar')).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: 'Download now' })).toBeNull();

    now({ recentOperations: [failed('op-1', 'The pack was refused.'), old] });
    expect(await panel.findByText('The pack was refused.')).toBeInTheDocument();
    expect(panel.getByRole('button', { name: 'Download now' })).toBeInTheDocument();
    expect(panel.queryByRole('progressbar')).toBeNull();
    // Asked again once the install is over.
    await waitFor(() => {
      expect(called(calls, 'worlds_prepared').length).toBeGreaterThan(before);
    });
  });

  it('shows Download ahead done when the room’s installation holds what it plays', async () => {
    const closed = {
      ...theirs,
      hosting: false,
      online: 0,
      pack: null,
      lastPack: { version: '33333333-3333-4333-8333-333333333333', sha256: 'cd'.repeat(32) },
    };
    const { calls } = setup({
      worlds_rooms: () => [mine, closed],
      worlds_room: () => ({ room: closed, members: [] }),
      worlds_prepared: () => true,
    });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const panel = within(await screen.findByRole('region', { name: 'Get ready early' }));
    expect(await panel.findByText(/^Everything’s downloaded/)).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: 'Download now' })).toBeNull();
    expect(called(calls, 'worlds_prepared')[0]?.args).toEqual({ room: OTHER });
    expect(called(calls, 'worlds_instance')).toHaveLength(0);
  });

  it('tells a member when a watched world opens, switched on from the closed world’s card', async () => {
    const closed = { ...theirs, hosting: false, online: 0 };
    let watched: string[] = [];
    const { calls } = setup({
      worlds_rooms: () => [mine, closed],
      worlds_room: () => ({ room: closed, members: [] }),
      worlds_watched: () => watched,
      worlds_watch: (args) => {
        watched = args.on === true ? [String(args.room)] : [];
        return watched;
      },
    });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const toggle = await screen.findByRole('switch', { name: 'Tell me when the world opens' });
    expect(toggle).not.toBeChecked();
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(toggle).toBeChecked();
    });
    expect(called(calls, 'worlds_watch')[0]?.args).toEqual({ room: OTHER, on: true });
    fireEvent.click(toggle);
    await waitFor(() => {
      expect(toggle).not.toBeChecked();
    });
    expect(called(calls, 'worlds_watch')[1]?.args).toEqual({ room: OTHER, on: false });
  });

  it('tells a member of an open world who has it open, and an owner not a friend to add them', async () => {
    setup({
      worlds_room: () => ({ room: theirs, members: [] }),
    });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const card = within(await screen.findByRole('region', { name: '1 of 8 playing' }));
    expect(card.getByText(/has the world open/)).toBeInTheDocument();
    expect(card.queryByRole('button', { name: 'Ask them to open it' })).toBeNull();
  });

  it('shows no room settings to a member', async () => {
    setup({ worlds_room: () => ({ room: theirs, members: [] }) });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    await screen.findByRole('heading', { level: 2, name: 'Friend world' });
    expect(screen.queryByRole('region', { name: 'Room settings' })).toBeNull();
  });

  it('opens a friend’s world when it is a room here, else asks the friend for an invite', async () => {
    askedWorlds.clear();
    const person = (id: string, nick: string, playing: string) => ({
      id,
      nick,
      at: 1,
      online: true,
      playing,
    });
    const LENA = '33333333-3333-4333-8333-333333333333';
    const { calls } = setup({
      friends_state: () => ({
        signedIn: true,
        connected: true,
        me: { id: ME, nick: 'Host_Player' },
        friends: [person(FRIEND, 'Misha', '🌍 Friend world'), person(LENA, 'Lena', '🌍 Island')],
        incoming: [],
        outgoing: [],
        blocked: [],
        rooms: [],
        unread: 0,
        visible: true,
        sanction: null,
        problem: null,
      }),
      friends_open_direct: (args) => `chat-${String(args.id)}`,
      friends_send: (args) => ({ id: 9, room: args.room, sender: ME, body: args.body, created: 1 }),
    });
    const panel = within(await screen.findByRole('region', { name: /Friends online/ }));
    // Lena is in a world that is no room here: ask her, once.
    fireEvent.click(
      panel.getByRole('button', { name: 'Ask Lena for an invite to \u2068Island\u2069' }),
    );
    expect(await panel.findByText('Request sent')).toBeVisible();
    expect(called(calls, 'friends_send')).toEqual([
      { cmd: 'friends_send', args: { room: `chat-${LENA}`, body: '🙋 world Island' } },
    ]);
    expect(panel.queryByRole('button', { name: /Ask Lena/ })).toBeNull();
    // Misha plays in a room this player is in: it opens.
    fireEvent.click(panel.getByRole('button', { name: 'Open \u2068Friend world\u2069' }));
    expect(await screen.findByRole('heading', { name: 'Our base' })).toBeInTheDocument();
  });

  it('lets a desktop owner start and cancel a stopped-world host handoff', async () => {
    const HANDOFF = '99999999-9999-4999-8999-999999999999';
    let offer: Record<string, unknown> | null = null;
    const { calls } = setup({
      worlds_room: () => ({
        room: { ...mine, handoff: offer },
        members: [
          {
            account: ME,
            nick: 'Host_Player',
            role: 'owner',
            state: 'active',
            joined: 1_700_000_000,
            playing: false,
          },
          {
            account: FRIEND,
            nick: 'Misha',
            role: 'member',
            state: 'active',
            joined: 1_700_000_010,
            playing: false,
          },
        ],
      }),
      worlds_handoff_start: (args) => {
        offer = {
          id: HANDOFF,
          sourceAccount: ME,
          sourceNick: 'Host_Player',
          targetAccount: args.targetAccount,
          targetNick: 'Misha',
          expectedRevision: 1,
          manifestSha256: 'a'.repeat(64),
          totalBytes: 4_096,
          fileCount: 3,
          state: 'offered',
          until: 1_800_000_000,
          giverEndpoint: 'giver-ep',
          takerEndpoint: null,
        };
        return offer;
      },
      worlds_handoff_cancel: () => {
        offer = null;
        return null;
      },
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const manage = within(await screen.findByRole('region', { name: 'Room settings' }));
    fireEvent.click(manage.getByRole('button', { name: 'Hand off' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Hand off hosting' }));
    expect(dialog.getByLabelText('New host')).toHaveValue(FRIEND);
    fireEvent.click(dialog.getByRole('button', { name: 'Start handoff' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_handoff_start')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_handoff_start')[0]?.args).toEqual({
      room: ROOM,
      targetAccount: FRIEND,
    });
    const banner = within(await screen.findByRole('region', { name: 'Hand off hosting' }));
    expect(banner.getByText(/^Handing over/)).toBeInTheDocument();
    fireEvent.click(banner.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_handoff_cancel')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_handoff_cancel')[0]?.args).toEqual({
      room: ROOM,
      handoff: HANDOFF,
    });
  });

  it('disables Room settings handoff while hosting and links betterHost hint to quick handoff', async () => {
    const { calls } = setup({
      worlds_state: () => ({
        ...idle,
        hosting: {
          room: ROOM,
          world: WORLD,
          phase: 'ready',
          players: ['Host_Player', 'Misha'],
          ended: null,
          reopening: false,
          betterHost: { nick: 'Misha', worstMs: 28, nowMs: 112 },
        },
      }),
      worlds_room: () => ({
        room: { ...mine, hosting: true, online: 2 },
        members: [
          {
            account: ME,
            nick: 'Host_Player',
            role: 'owner',
            state: 'active',
            joined: 1_700_000_000,
            playing: true,
          },
          {
            account: FRIEND,
            nick: 'Misha',
            role: 'member',
            state: 'active',
            joined: 1_700_000_010,
            playing: true,
          },
        ],
      }),
      worlds_stop_hosting: () => null,
      worlds_handoff_start: () => ({
        id: '99999999-9999-4999-8999-999999999998',
        sourceAccount: ME,
        sourceNick: 'Host_Player',
        targetAccount: FRIEND,
        targetNick: 'Misha',
        expectedRevision: 1,
        manifestSha256: 'a'.repeat(64),
        totalBytes: 2_048,
        fileCount: 2,
        state: 'offered',
        until: 1_800_000_000,
        giverEndpoint: 'giver-ep',
        takerEndpoint: null,
      }),
    });
    const card = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
    fireEvent.click(card.getByRole('button', { name: 'Details' }));
    const manage = within(await screen.findByRole('region', { name: 'Room settings' }));
    expect(manage.getByRole('button', { name: 'Hand off' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    const members = within(await screen.findByRole('region', { name: /^Members/ }));
    fireEvent.click(members.getByRole('button', { name: /Hand off to .*Misha/ }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Hand off hosting' }));
    expect(dialog.getByText(/The world is open right now/)).toBeInTheDocument();
    fireEvent.click(dialog.getByRole('button', { name: 'Close world and hand off' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_handoff_start')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_stop_hosting')).toHaveLength(1);
    expect(called(calls, 'worlds_handoff_start')[0]?.args).toEqual({
      room: ROOM,
      targetAccount: FRIEND,
    });
  });

  it('shows incoming handoff offer to the target member on desktop and lets them accept', async () => {
    const HANDOFF = '99999999-9999-4999-8999-999999999997';
    const incomingRoom = {
      ...theirs,
      hosting: false,
      online: 0,
      handoff: {
        id: HANDOFF,
        sourceAccount: FRIEND,
        sourceNick: 'Misha',
        targetAccount: ME,
        targetNick: 'Host_Player',
        expectedRevision: 1,
        manifestSha256: 'b'.repeat(64),
        totalBytes: 5_242_880,
        fileCount: 42,
        state: 'offered',
        until: 1_800_000_000,
        giverEndpoint: 'giver-ep',
        takerEndpoint: null,
      },
    };
    const { calls } = setup({
      worlds_rooms: () => [incomingRoom],
      worlds_room: () => ({ room: incomingRoom, members: [] }),
      worlds_handoff_accept: () => ({
        ...local,
        id: '77777777-7777-4777-8777-777777777777',
        room: OTHER,
        eulaAccepted: false,
      }),
    });
    fireEvent.click(
      within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
        'button',
        { name: 'Details' },
      ),
    );
    const banner = within(await screen.findByRole('region', { name: 'Hand off hosting' }));
    expect(
      banner.getByText('\u2068Misha\u2069 is handing over \u2068Friend world\u2069 to you'),
    ).toBeInTheDocument();
    expect(banner.getByText(/42 files/)).toBeInTheDocument();
    fireEvent.click(banner.getByRole('button', { name: 'Accept' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_handoff_accept')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_handoff_accept')[0]?.args).toEqual({
      room: OTHER,
      handoff: HANDOFF,
    });
  });

  it('offers a handoff again after a failed or older transfer on this computer', async () => {
    const HANDOFF = '99999999-9999-4999-8999-999999999996';
    const incomingRoom = {
      ...theirs,
      hosting: false,
      online: 0,
      handoff: {
        id: HANDOFF,
        sourceAccount: FRIEND,
        sourceNick: 'Misha',
        targetAccount: ME,
        targetNick: 'Host_Player',
        expectedRevision: 1,
        manifestSha256: 'b'.repeat(64),
        totalBytes: 5_242_880,
        fileCount: 42,
        state: 'offered',
        until: 1_800_000_000,
        giverEndpoint: 'giver-ep',
        takerEndpoint: null,
      },
    };
    for (const [handoffId, accept] of [
      ['99999999-9999-4999-8999-999999999995', 'Accept'],
      [HANDOFF, 'Accept again'],
    ] as const) {
      setup({
        worlds_state: () => ({
          ...idle,
          handoff: {
            room: OTHER,
            handoffId,
            role: 'target',
            phase: 'failed',
            bytes: 0,
            totalBytes: 5_242_880,
            files: 0,
            totalFiles: 42,
            error: 'network',
          },
        }),
        worlds_rooms: () => [incomingRoom],
        worlds_room: () => ({ room: incomingRoom, members: [] }),
      });
      fireEvent.click(
        within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
          'button',
          { name: 'Details' },
        ),
      );
      const banner = within(await screen.findByRole('region', { name: 'Hand off hosting' }));
      expect(banner.getByRole('button', { name: accept })).toBeInTheDocument();
      expect(banner.getByRole('button', { name: 'Decline' })).toBeInTheDocument();
      cleanup();
    }
  });

  it('tells a target member on a phone to open Fenek on a computer to accept a handoff', async () => {
    const HANDOFF = '99999999-9999-4999-8999-999999999996';
    const originalUa = navigator.userAgent;
    Object.defineProperty(navigator, 'userAgent', {
      value: 'Mozilla/5.0 (Linux; Android 14)',
      configurable: true,
    });
    try {
      const incomingRoom = {
        ...theirs,
        hosting: false,
        online: 0,
        handoff: {
          id: HANDOFF,
          sourceAccount: FRIEND,
          sourceNick: 'Misha',
          targetAccount: ME,
          targetNick: 'Host_Player',
          expectedRevision: 1,
          manifestSha256: 'c'.repeat(64),
          totalBytes: 1_048_576,
          fileCount: 10,
          state: 'offered',
          until: 1_800_000_000,
          giverEndpoint: 'giver-ep',
          takerEndpoint: null,
        },
      };
      setup({
        worlds_rooms: () => [incomingRoom],
        worlds_room: () => ({ room: incomingRoom, members: [] }),
      });
      fireEvent.click(
        within((await screen.findByText('Friend world')).closest('li') as HTMLElement).getByRole(
          'button',
          { name: 'Details' },
        ),
      );
      const banner = within(await screen.findByRole('region', { name: 'Hand off hosting' }));
      expect(
        banner.getByText('Open Fenek on a computer to accept this world and host it.'),
      ).toBeInTheDocument();
      expect(banner.queryByRole('button', { name: 'Accept' })).toBeNull();
      expect(banner.getByRole('button', { name: 'Decline' })).toBeInTheDocument();
    } finally {
      Object.defineProperty(navigator, 'userAgent', {
        value: originalUa,
        configurable: true,
      });
    }
  });

  it('edits view distance, simulation distance, allow flight and up to 20 players in server settings', async () => {
    const { calls } = setup({
      worlds_change_settings: (args) => ({
        ...local,
        settings: { ...local.settings, ...(args.change as Record<string, unknown>) },
      }),
    });
    const manage = await openMine();
    fireEvent.click(manage.getByRole('button', { name: 'Change server settings' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Server settings' }));
    fireEvent.change(dialog.getByLabelText('Max players'), { target: { value: '20' } });
    expect(
      dialog.getByText('More than 10 players increases CPU and memory load on your computer.'),
    ).toBeInTheDocument();
    fireEvent.change(dialog.getByLabelText('View distance'), { target: { value: '14' } });
    fireEvent.change(dialog.getByLabelText('Simulation distance'), { target: { value: '6' } });
    fireEvent.click(dialog.getByLabelText('Allow flight (recommended with mods)'));
    fireEvent.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_change_settings')[0]?.args).toEqual({
        world: WORLD,
        change: {
          difficulty: local.settings.difficulty,
          gameMode: local.settings.gameMode,
          pvp: local.settings.pvp,
          maxPlayers: 20,
          viewDistance: 14,
          simulationDistance: 6,
          allowFlight: true,
          keepOpen: false,
          sandbox: false,
        },
      });
    });
  });

  it('unbans a banned member from the room page', async () => {
    const { calls } = setup({
      worlds_room: () => ({
        room: mine,
        members: [
          {
            account: ME,
            nick: 'Host_Player',
            role: 'owner',
            state: 'active',
            joined: 1,
            playing: false,
          },
          {
            account: 'bad-1',
            nick: 'Banned_One',
            role: 'member',
            state: 'banned',
            joined: 2,
            playing: false,
          },
        ],
      }),
      worlds_moderate: () => null,
    });
    await openMine();
    const members = within(await screen.findByRole('region', { name: 'Members 1' }));
    fireEvent.click(members.getByRole('button', { name: 'Actions for Banned_One' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Unban' }));
    const confirm = within(await screen.findByRole('alertdialog'));
    fireEvent.click(confirm.getByRole('button', { name: 'Unban' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_moderate')[0]?.args).toEqual({
        room: ROOM,
        account: 'bad-1',
        action: 'unban',
      });
    });
  });

  it('lets a guest pick their own matching installation for a customMods room', async () => {
    const modded = instanceFixture({
      id: '33333333-3333-4333-8333-333333333333',
      displayName: 'Our Fabric Pack',
      versionId: '1.21.1',
      loader: { kind: 'fabric', version: '0.16.10' },
      health: 'ready',
    });
    const otherVersion = instanceFixture({
      id: '44444444-4444-4444-8444-444444444444',
      displayName: 'Old 1.20',
      versionId: '1.20.1',
      health: 'ready',
    });
    // Another room's installation plays only that room.
    const roomCopy = instanceFixture({
      id: '55555555-5555-4555-8555-555555555555',
      displayName: 'Room copy',
      versionId: '1.21.1',
      loader: { kind: 'fabric', version: '0.16.10' },
      health: 'ready',
      worldRoom: ROOM,
    });
    const customRoom: WorldsRoom = {
      ...mine,
      id: '99999999-9999-4999-8999-999999999999',
      name: 'Friends Custom',
      role: 'member',
      world: null,
      kind: 'single',
      hosting: true,
      customMods: true,
    };
    const { calls } = setup(
      {
        worlds_rooms: () => [customRoom],
        worlds_state: () => ({
          ...idle,
          guest: {
            room: customRoom.id,
            connected: true,
            reconnecting: false,
            refused: null,
            path: 'direct',
            relayPlace: null,
          },
        }),
        worlds_play: () => ({ runId: 'r1' }),
      },
      true,
      {},
      [roomCopy, modded, otherVersion],
    );
    expect(await screen.findByText('This world uses custom mods')).toBeInTheDocument();
    const select = screen.getByLabelText<HTMLSelectElement>('Installation to launch');
    expect(select.value).toBe(modded.id);
    expect(screen.queryByRole('option', { name: 'Old 1.20' })).toBeNull();
    expect(screen.queryByRole('option', { name: 'Room copy' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    await waitFor(() => {
      expect(called(calls, 'worlds_play')).toHaveLength(1);
    });
    expect(called(calls, 'worlds_instance')).toHaveLength(0);
    const payload = (called(calls, 'worlds_play')[0]?.args.request as { payload: unknown }).payload;
    expect(payload).toEqual({ room: customRoom.id, instanceId: modded.id });
  });

  describe('instead of a refusal', () => {
    const game: AppSnapshot['currentRun'] = {
      runId: 'run-1',
      kind: 'game',
      instanceId: 'i-1',
      state: 'running',
      startedAt: '2026-12-31T10:00:00Z',
      endedAt: null,
      exitCode: null,
      durationMs: null,
      drainTimedOut: false,
      outputTail: [],
      outputLinesDropped: 0,
      error: null,
      loggingDegraded: false,
      signal: null,
      diagnosis: null,
      server: null,
    };
    const ownOpen = (open: boolean): WorldsState => ({
      ...idle,
      solo: {
        instanceId: 'i-1',
        reach: 'linked',
        world: { folder: 'island', name: 'My island' },
        open: open
          ? { room: 'r-solo', folder: 'island', players: ['Lesha_Craft'], backupAt: null }
          : null,
        opening: false,
        failed: null,
        missingMods: [],
        limit: 8,
      },
    });
    /** A friend's room beside the player's own open world, whose game answers `answer`. */
    async function besideOwn(answer: 'saving' | 'ask', room: Partial<WorldsRoom> = {}) {
      let snapshot = snapshotFixture({ currentRun: game });
      const { calls } = setup(
        {
          get_app_snapshot: () => snapshot,
          worlds_state: () => ownOpen(true),
          worlds_room: () => ({ room: { ...theirs, ...room }, members: [] }),
          stop_game: () => answer,
        },
        true,
        { initialRoom: OTHER },
      );
      act(() => {
        appStore.refresh();
      });
      const run = async (currentRun: AppSnapshot['currentRun']) => {
        snapshot = { ...snapshot, currentRun, revision: snapshot.revision + 1 };
        await act(async () => {
          appStore.refresh();
          await Promise.resolve();
        });
      };
      const over = () => run(null);
      fireEvent.click(await screen.findByRole('button', { name: strings.worlds.join }));
      const dialog = within(await screen.findByRole('dialog', { name: /Friend world/ }));
      return { calls, dialog, over, run };
    }
    const own = strings.worlds.leaveOwn;

    it.each([
      ['worlds_join', {}],
      ['worlds_wake_join', { hosting: false, sleeping: true }],
    ])('closes the own open world with a save, then sends %s', async (command, room) => {
      const { calls, dialog, over } = await besideOwn('saving', room);
      expect(dialog.getByText(/My island/)).toBeVisible();
      expect(dialog.getByText(/Lesha_Craft/)).toBeVisible();
      fireEvent.click(dialog.getByRole('button', { name: own.yes }));
      expect(await dialog.findByRole('button', { name: own.saving })).toBeVisible();
      expect(JSON.stringify(called(calls, 'stop_game')[0]?.args)).toContain('"how":"save"');
      // The game is over, the world is still being closed for friends.
      await over();
      expect(called(calls, command)).toHaveLength(0);
      await act(async () => {
        await emit('worlds://state', ownOpen(false));
      });
      await waitFor(() => {
        expect(called(calls, command)).toHaveLength(1);
      });
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    it('waits for a game that saves as long as the launcher does elsewhere', async () => {
      const { calls, dialog, run } = await besideOwn('saving');
      fireEvent.click(dialog.getByRole('button', { name: own.yes }));
      expect(await dialog.findByRole('button', { name: own.saving })).toBeVisible();
      // Quiet too long while closing: the launcher's own answer, not a timer of the dialog.
      await run({ ...game, state: 'stopping', stopOverdue: true });
      expect(await dialog.findByText(strings.runs.stopOverdue)).toBeVisible();
      expect(dialog.getByRole('button', { name: strings.runs.stopConfirm })).toBeVisible();
      fireEvent.click(dialog.getByRole('button', { name: strings.runs.keepWaiting }));
      await waitFor(() => {
        expect(JSON.stringify(called(calls, 'stop_game')[1]?.args)).toContain('"how":"wait"');
      });
      await run({ ...game, state: 'stopping', stopOverdue: false });
      expect(await dialog.findByRole('button', { name: own.saving })).toBeVisible();
      expect(dialog.queryByText(strings.runs.stopOverdue)).toBeNull();
    });

    it('asks before a stop that loses what is not saved, and stays when told', async () => {
      const { calls, dialog } = await besideOwn('ask');
      fireEvent.click(dialog.getByRole('button', { name: own.yes }));
      expect(await dialog.findByText(strings.runs.stopWarning)).toBeVisible();
      expect(dialog.getByRole('button', { name: strings.runs.stopConfirm })).toBeVisible();
      fireEvent.click(dialog.getByRole('button', { name: own.no }));
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(called(calls, 'worlds_join')).toHaveLength(0);
      expect(called(calls, 'stop_game')).toHaveLength(1);
    });

    it('closes another running game before Play in a friend\u2019s world', async () => {
      let snapshot = snapshotFixture({
        instances: [instanceFixture({ id: 'i-1', displayName: 'Survival' })],
        currentRun: game,
      });
      const { calls } = setup(
        {
          get_app_snapshot: () => snapshot,
          worlds_state: () => guestIn(OTHER),
          worlds_room: () => ({ room: theirs, members: [] }),
          worlds_instance: () => ({ instanceId: 'i-2', ready: true, consent: null }),
          stop_game: () => 'saving',
        },
        true,
        { initialRoom: OTHER },
      );
      act(() => {
        appStore.refresh();
      });
      fireEvent.click(await screen.findByRole('button', { name: 'Play' }));
      const dialog = within(await screen.findByRole('dialog', { name: /Friend world/ }));
      expect(dialog.getByText(/Survival/)).toBeVisible();
      fireEvent.click(dialog.getByRole('button', { name: own.closeGame }));
      expect(await dialog.findByRole('button', { name: own.closingGame })).toBeVisible();
      expect(called(calls, 'worlds_instance')).toHaveLength(0);
      snapshot = { ...snapshot, currentRun: null, revision: snapshot.revision + 1 };
      await act(async () => {
        appStore.refresh();
        await Promise.resolve();
      });
      await waitFor(() => {
        expect(called(calls, 'worlds_play')).toHaveLength(1);
      });
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    const hosting = (beside: { plain: boolean; modded: boolean }): WorldsState => ({
      ...idle,
      hosting: {
        room: ROOM,
        world: WORLD,
        phase: 'ready',
        players: ['Host_Player', 'Lesha_Craft'],
        paths: {},
        pings: {},
        betterHost: null,
        ended: null,
        reopening: false,
        clean: null,
        health: null,
        beside,
      },
    });
    /** Join in a friend's room beside the player's own open room. */
    async function besideRoom(
      beside: { plain: boolean; modded: boolean },
      playing: boolean,
      room: Partial<WorldsRoom> = {},
    ) {
      let snapshot = snapshotFixture({
        instances: [instanceFixture({ id: 'i-1', worldRoom: ROOM })],
        currentRun: playing ? game : null,
      });
      const { calls } = setup(
        {
          get_app_snapshot: () => snapshot,
          worlds_state: () => hosting(beside),
          worlds_room: () => ({ room: { ...theirs, ...room }, members: [] }),
          stop_game: () => 'saving',
        },
        true,
        { initialRoom: OTHER },
      );
      act(() => {
        appStore.refresh();
      });
      await screen.findByRole('button', { name: strings.worlds.stopHosting });
      const over = async () => {
        snapshot = { ...snapshot, currentRun: null, revision: snapshot.revision + 1 };
        await act(async () => {
          appStore.refresh();
          await Promise.resolve();
        });
      };
      fireEvent.click(await screen.findByRole('button', { name: strings.worlds.join }));
      return { calls, over };
    }

    it('joins a friend beside the own open room, at once where nothing has to close', async () => {
      const { calls } = await besideRoom({ plain: true, modded: true }, false);
      await waitFor(() => {
        expect(called(calls, 'worlds_join')).toHaveLength(1);
      });
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    it('closes only the game when the own room can stay open', async () => {
      const { calls, over } = await besideRoom({ plain: true, modded: false }, true);
      const dialog = within(await screen.findByRole('dialog', { name: /Friend world/ }));
      expect(dialog.getByText(own.stays({ world: '\u2068Our base\u2069' }))).toBeVisible();
      expect(dialog.queryByText(/Lesha_Craft/)).toBeNull();
      fireEvent.click(dialog.getByRole('button', { name: own.go }));
      await over();
      await waitFor(() => {
        expect(called(calls, 'worlds_join')).toHaveLength(1);
      });
      expect(called(calls, 'worlds_stop_hosting')).toHaveLength(0);
    });

    it('closes the own room first when the memory is short for both', async () => {
      const { calls } = await besideRoom({ plain: true, modded: false }, false, {
        customMods: true,
      });
      const dialog = within(await screen.findByRole('dialog', { name: /Friend world/ }));
      expect(dialog.getByText(/Lesha_Craft/)).toBeVisible();
      expect(dialog.queryByText(/Host_Player/)).toBeNull();
      fireEvent.click(dialog.getByRole('button', { name: own.yes }));
      await waitFor(() => {
        expect(called(calls, 'worlds_join')).toHaveLength(1);
      });
      const order = calls.map((c) => c.cmd).filter((c) => /stop_hosting|worlds_join$/.test(c));
      expect(order).toEqual(['worlds_stop_hosting', 'worlds_join']);
    });

    it('shows both worlds with their own buttons', async () => {
      const both = { ...hosting({ plain: true, modded: true }), guest: guestIn(OTHER).guest };
      const { calls } = setup({ worlds_state: () => both });
      const band = within(await screen.findByRole('region', { name: strings.worlds.state.label }));
      expect(await band.findByText(/Our base/)).toBeVisible();
      expect(band.getByText(/Friend world/)).toBeVisible();
      expect(band.getAllByRole('button', { name: strings.worlds.play })).toHaveLength(2);
      fireEvent.click(band.getByRole('button', { name: strings.worlds.disconnect }));
      await waitFor(() => {
        expect(called(calls, 'worlds_disconnect')).toHaveLength(1);
      });
      fireEvent.click(band.getByRole('button', { name: strings.worlds.stopHosting }));
      await waitFor(() => {
        expect(called(calls, 'worlds_stop_hosting')).toHaveLength(1);
      });
    });

    it('says what to do when the memory is short for a world', async () => {
      const short = strings.worlds.shortOfMemory;
      const onPickGame = vi.fn();
      setup(
        {
          worlds_host: () => {
            throw Object.assign(new Error('short'), {
              code: 'INSUFFICIENT_MEMORY',
              retryable: false,
              diagnosticId: 'd',
              params: { physicalMib: 6144, neededMib: 7168 },
              template: 'x',
            });
          },
        },
        true,
        { onPickGame },
      );
      const openRoom = async () => {
        const row = within((await screen.findByText('Our base')).closest('li') as HTMLElement);
        fireEvent.click(row.getByRole('button', { name: strings.worlds.host }));
        return within(await screen.findByRole('dialog', { name: short.title }));
      };
      let dialog = await openRoom();
      expect(dialog.getByText(short.text({ have: '6', need: '7' }))).toBeVisible();
      fireEvent.click(dialog.getByRole('button', { name: short.singleAction }));
      expect(onPickGame).toHaveBeenCalledOnce();
      expect(screen.queryByRole('dialog')).toBeNull();
      // From the list the room's page opens with the choice of a friend.
      dialog = await openRoom();
      fireEvent.click(dialog.getByRole('button', { name: short.handoffAction }));
      expect(await screen.findByRole('dialog', { name: 'Hand off hosting' })).toBeVisible();
    });
  });
});
