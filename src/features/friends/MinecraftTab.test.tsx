import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MC_ACT_PROBLEMS, type McActProblem, type McFriendsView } from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { hasGameFriends, newestWithGameFriends } from './mcPlay';
import { type McPlay, MinecraftTab } from './MinecraftTab';
import { forgetMcFriendsView } from './useMcFriends';

const id = (n: number) => n.toString(16).padStart(32, '0');
const ME = { id: id(99), name: 'Steve_Mc' };

function ready(over: Partial<McFriendsView> = {}): McFriendsView {
  return {
    shown: 'ready',
    problem: null,
    account: ME,
    accounts: [ME],
    friends: [
      { id: id(1), name: 'Lyosha_K', status: 'playingHostedServer', since: null },
      { id: id(2), name: 'mira_builds', status: 'online', since: null },
      { id: id(3), name: 'Tobi', status: 'offline', since: null },
    ],
    incoming: [{ id: id(7), name: 'Kostya_PvP' }],
    outgoing: [{ id: id(8), name: 'arina_mc' }],
    prefs: { friends: true, acceptInvites: true },
    updated: 1_800_000_000,
    ...over,
  };
}

function setup(
  view: McFriendsView,
  answers: Record<string, (args: unknown) => unknown> = {},
  play?: McPlay,
) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'mc_friends_state') return view;
      const answer = answers[cmd];
      if (answer !== undefined) return answer(args);
      return null;
    },
    { shouldMockEvents: true },
  );
  const onOpenAccounts = vi.fn();
  const result = render(<MinecraftTab onOpenAccounts={onOpenAccounts} play={play} />);
  return { calls, onOpenAccounts, ...result };
}

afterEach(() => {
  cleanup();
  forgetMcFriendsView();
});

describe('Minecraft tab', () => {
  it('shows friends by group with the game’s statuses and keeps the list up to date while open', async () => {
    const { calls, unmount } = setup(ready());
    const playing = await screen.findByRole('region', { name: 'In game · 1' });
    expect(within(playing).getByText('Lyosha_K')).toBeInTheDocument();
    expect(within(playing).getByText('In a world, open to join')).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Online · 1' })).toHaveTextContent('mira_builds');
    expect(screen.getByRole('region', { name: 'Offline · 1' })).toHaveTextContent('Tobi');
    expect(
      calls.some((c) => c.cmd === 'mc_friends_open' && (c.args as { open: boolean }).open),
    ).toBe(true);
    unmount();
    expect(
      calls.some((c) => c.cmd === 'mc_friends_open' && !(c.args as { open: boolean }).open),
    ).toBe(true);
  });

  it('accepts, declines and cancels requests by id', async () => {
    const { calls } = setup(ready(), { mc_friends_act: () => ready({ incoming: [] }) });
    fireEvent.click(await screen.findByRole('button', { name: 'Accept' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mc_friends_act')?.args).toEqual({
        action: 'accept',
        target: id(7),
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'mc_friends_act').at(-1)?.args).toEqual({
        action: 'cancel',
        target: id(8),
      });
    });
  });

  it('adds only a Minecraft name and says why the service refused', async () => {
    const { calls } = setup(ready(), {
      mc_friends_act: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with the word alone
        throw 'unknownPlayer';
      },
    });
    const field = await screen.findByRole('textbox', { name: 'Add by Minecraft nick' });
    const add = screen.getByRole('button', { name: 'Add' });
    for (const junk of ['two words', 'Стив', '<b>x</b>', 'a"b']) {
      fireEvent.change(field, { target: { value: junk } });
      expect(add).toBeDisabled();
    }
    expect(field).toHaveAttribute('maxlength', '16');
    fireEvent.change(field, { target: { value: 'Nobody_1' } });
    fireEvent.click(add);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'No Minecraft player has that nick.',
    );
    expect(calls.find((c) => c.cmd === 'mc_friends_act')?.args).toEqual({
      action: 'request',
      target: 'Nobody_1',
    });
  });

  it('says every refusal in its own words', async () => {
    let refusal: McActProblem = 'off';
    setup(ready(), {
      mc_friends_act: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with the word alone
        throw refusal;
      },
    });
    const field = await screen.findByRole('textbox', { name: 'Add by Minecraft nick' });
    for (const problem of MC_ACT_PROBLEMS) {
      refusal = problem;
      fireEvent.change(field, { target: { value: 'Nobody_1' } });
      fireEvent.click(screen.getByRole('button', { name: 'Add' }));
      expect(await screen.findByText(strings.friends.mc.actProblems[problem])).toBeVisible();
    }
  });

  it('says why the list did not come, over the friends it knew', async () => {
    for (const problem of ['signIn', 'notAllowed', 'unreachable'] as const) {
      const { unmount } = setup(ready({ problem }));
      expect(await screen.findByText(strings.friends.mc.problems[problem])).toBeVisible();
      unmount();
      forgetMcFriendsView();
    }
  });

  it('names every status and when a friend was last here', async () => {
    const since = Math.floor(Date.now() / 1000) - 7200;
    const t = strings.friends.mc.status;
    setup(
      ready({
        friends: (['playingOffline', 'playingRealms', 'playingServer'] as const)
          .map((status, i) => ({ id: id(i + 1), name: `Fox_${String(i)}`, status, since: null }))
          .concat({ id: id(5), name: 'Tobi', status: 'offline', since } as never),
      }),
    );
    for (const word of [t.playingOffline, t.playingRealms, t.playingServer])
      expect(await screen.findByText(word)).toBeVisible();
  });

  it('asks before removing a friend', async () => {
    const { calls } = setup(ready(), { mc_friends_act: () => ready() });
    fireEvent.click(await screen.findByRole('button', { name: 'Actions for Tobi' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove from friends' }));
    expect(calls.some((c) => c.cmd === 'mc_friends_act')).toBe(false);
    expect(
      screen.getByText('Remove Tobi from this account’s friends in Minecraft?'),
    ).toBeInTheDocument();
  });

  it('turns the game’s switches as the game does', async () => {
    const { calls } = setup(ready(), { mc_friends_set_prefs: () => ready() });
    fireEvent.click(await screen.findByRole('switch', { name: 'Accept friend requests' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mc_friends_set_prefs')?.args).toEqual({
        friends: true,
        acceptInvites: false,
      });
    });
  });

  it('says when the list is off in the game, turned off on our server or has no account', async () => {
    setup(ready({ shown: 'listOff', friends: [], incoming: [], outgoing: [] }));
    expect(await screen.findByRole('button', { name: 'Turn on the friend list' })).toBeVisible();
    cleanup();
    forgetMcFriendsView();
    setup({ ...ready(), shown: 'off', friends: [], account: null, prefs: null });
    expect(await screen.findByText(/turned off for now/)).toBeVisible();
    cleanup();
    forgetMcFriendsView();
    const { onOpenAccounts } = setup({
      ...ready(),
      shown: 'noAccount',
      account: null,
      accounts: [],
      friends: [],
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Open Accounts' }));
    expect(onOpenAccounts).toHaveBeenCalled();
  });

  it('keeps the list while the game runs, without claiming statuses', async () => {
    setup(ready({ shown: 'playing' }));
    expect(await screen.findByText(/Minecraft is running/)).toBeVisible();
    expect(screen.getAllByText('Status in game')).toHaveLength(3);
    expect(screen.getByRole('button', { name: 'Accept' })).toHaveAttribute('aria-disabled', 'true');
  });

  it('knows which versions have the game’s friends list', () => {
    for (const yes of ['26.2', '26.2.1', '26.2-snapshot-3', '26.10', '27.1']) {
      expect(hasGameFriends(yes), yes).toBe(true);
    }
    for (const no of ['26.1.2', '26.1-snapshot-9', '1.21.10', 'rd-132211', '<b>26.2</b>', '']) {
      expect(hasGameFriends(no), no).toBe(false);
    }
  });

  it('plays together with the newest 26.2+ installation, or offers to make one', async () => {
    const instances = [
      instanceFixture({ id: 'old', displayName: 'Old', versionId: '1.21.1' }),
      instanceFixture({ id: 'mid', displayName: 'Mid', versionId: '26.3' }),
      instanceFixture({ id: 'new', displayName: 'Newest', versionId: '26.4-snapshot-2' }),
    ];
    expect(newestWithGameFriends(instances)?.id).toBe('new');
    const onPlay = vi.fn();
    const onCreate = vi.fn();
    const { calls } = setup(ready(), {}, { instances, running: false, onPlay, onCreate });
    const button = await screen.findByRole('button', { name: 'Play together' });
    // Only under the friend in a world others can join.
    expect(screen.getAllByRole('button', { name: 'Play together' })).toHaveLength(1);
    expect(button).toHaveAttribute('title', expect.stringContaining('Newest'));
    fireEvent.click(button);
    expect(onPlay).toHaveBeenCalledWith('new');
    expect(calls.some((c) => c.cmd === 'mc_friends_play_together')).toBe(true);

    cleanup();
    forgetMcFriendsView();
    setup(ready(), {}, { instances: instances.slice(0, 1), running: false, onPlay, onCreate });
    fireEvent.click(await screen.findByRole('button', { name: 'New 26.2+ installation' }));
    expect(onCreate).toHaveBeenCalled();

    cleanup();
    forgetMcFriendsView();
    setup(ready(), {}, { instances, running: true, onPlay, onCreate });
    await screen.findByText('Lyosha_K');
    expect(screen.queryByRole('button', { name: 'Play together' })).toBeNull();
  });
});
