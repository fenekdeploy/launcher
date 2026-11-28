import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { FriendsView, ModsShare, ModsShareCheck } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { forgetFriendsView } from '../friends/useFriends';
import { OpenCodeDialog, ShareCodeDialog } from './ShareCodeDialog';

const share: ModsShare = {
  code: 'K7QM-3XRP',
  version: '00000000-0000-4000-8000-000000000010',
  project: '00000000-0000-4000-8000-000000000001',
  title: 'Survival',
  created: 1_762_500_000,
  updated: 1_762_500_000,
};

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

function ipc(answers: Answers) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    const payload = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: payload });
    const answer = answers[cmd];
    if (answer === undefined) throw new Error(`unexpected ${cmd}`);
    return answer(payload);
  });
  return calls;
}

afterEach(() => {
  cleanup();
  forgetFriendsView();
});

describe('ShareCodeDialog', () => {
  const check: ModsShareCheck = { linked: 12, missing: [], left: 3, code: null };

  it('says what goes and what stays, then gives the code and its link', async () => {
    const calls = ipc({
      mods_share_check: () => check,
      mods_share: () => share,
      mods_share_members: () => ({ friends: [], othersCurrent: 0, othersOld: 0 }),
    });
    render(
      <ShareCodeDialog
        instance={instanceFixture({ displayName: 'Survival' })}
        onClose={() => undefined}
      />,
    );
    expect(
      await screen.findByText(/12 files from the catalog will be shared with this code/),
    ).toBeTruthy();
    expect(screen.getByText(/3 of your files will stay/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Get a code' }));
    expect(await screen.findByText('K7QM-3XRP')).toBeTruthy();
    expect(calls.filter((c) => c.cmd === 'mods_share')).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Copy link' })).toBeTruthy();
  });

  it('invites a friend with the pack’s card, which holds only the code', async () => {
    const kira = {
      id: '10000000-0000-4000-8000-000000000001',
      nick: 'Kira_Mine',
      at: 0,
      online: true,
      playing: null,
    };
    const view: FriendsView = {
      signedIn: true,
      connected: true,
      me: { id: '00000000-0000-4000-8000-000000000000', nick: 'Alex' },
      friends: [kira],
      incoming: [],
      outgoing: [],
      blocked: [],
      rooms: [],
      unread: 0,
      visible: true,
      sanction: null,
      problem: null,
    };
    const calls = ipc({
      mods_share_check: () => check,
      mods_share: () => share,
      mods_share_members: () => ({ friends: [], othersCurrent: 0, othersOld: 0 }),
      friends_state: () => view,
      friends_open_direct: (a) => `room-of-${String(a.id)}`,
      friends_send_pack: (a) => ({ id: 1, room: a.room, sender: '', body: '', created: 0 }),
      skins_heads: () => ({}),
      'plugin:event|listen': () => 1,
      'plugin:event|unlisten': () => null,
    });
    render(
      <ShareCodeDialog
        instance={instanceFixture({ displayName: 'Survival' })}
        onClose={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Get a code' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Invite friends' }));
    const window = screen.getByRole('dialog', { name: 'Invite to the pack' });
    fireEvent.click(await within(window).findByRole('button', { name: 'Invite Kira_Mine' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'friends_send_pack').map((c) => c.args)).toEqual([
        { room: `room-of-${kira.id}`, code: 'K7QM3XRP' },
      ]);
    });
    expect(await within(window).findByText('Sent')).toBeTruthy();
  });

  it('names the mods the catalog lacks and does not share', async () => {
    ipc({ mods_share_check: () => ({ ...check, missing: ['mods/own.jar'] }) });
    render(<ShareCodeDialog instance={instanceFixture()} onClose={() => undefined} />);
    expect(await screen.findByText('mods/own.jar')).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Get a code' }).disabled).toBe(
      true,
    );
  });

  it('keeps the code of an installation shared before', async () => {
    ipc({
      mods_share_check: () => ({ ...check, code: 'K7QM-3XRP' }),
      mods_share_changes: () => null,
      mods_share_members: () => ({ friends: [], othersCurrent: 0, othersOld: 0 }),
    });
    render(<ShareCodeDialog instance={instanceFixture()} onClose={() => undefined} />);
    expect(await screen.findByText('K7QM-3XRP')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Update for friends' })).toBeTruthy();
    expect(await screen.findByText('Your friends already have the same pack as you.')).toBeTruthy();
  });

  it('shows what friends will get before updating for them', async () => {
    const calls = ipc({
      mods_share_check: () => ({ ...check, code: 'K7QM-3XRP' }),
      mods_share_changes: () => ({
        game: null,
        loader: { from: 'Fabric 0.16.9', to: 'Fabric 0.16.10' },
        added: [{ title: 'Iris', icon: null, from: null, to: '1.8.0' }],
        updated: [],
        removed: [{ title: 'Lithium', icon: null, from: '0.14', to: null }],
        addedCount: 1,
        updatedCount: 0,
        removedCount: 1,
      }),
      mods_share: () => share,
      mods_share_members: () => ({ friends: [], othersCurrent: 0, othersOld: 0 }),
    });
    render(<ShareCodeDialog instance={instanceFixture()} onClose={() => undefined} />);
    expect(await screen.findByText('What friends will get')).toBeTruthy();
    expect(screen.getByText('Added: 1 · Removed: 1')).toBeTruthy();
    expect(screen.getByText('Fabric 0.16.9 → Fabric 0.16.10')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Update for friends' }));
    expect(await screen.findByText('K7QM-3XRP')).toBeTruthy();
    expect(calls.filter((c) => c.cmd === 'mods_share')).toHaveLength(1);
  });

  it('lists friends who have the pack by nick and counts the rest ("Installed by")', async () => {
    const ana = '0190a000-0000-7000-8000-000000000002';
    const calls = ipc({
      mods_share_check: () => ({ ...check, code: 'K7QM-3XRP' }),
      mods_share_changes: () => null,
      mods_share_members: () => ({
        friends: [
          { id: ana, nick: 'Ana', current: true },
          { id: '0190a000-0000-7000-8000-000000000003', nick: 'Bo', current: false },
        ],
        othersCurrent: 2,
        othersOld: 1,
      }),
      mods_share_member_remove: () => null,
    });
    render(<ShareCodeDialog instance={instanceFixture()} onClose={() => undefined} />);
    expect(await screen.findByText('Ana')).toBeTruthy();
    expect(screen.getByText('Installed by')).toBeTruthy();
    expect(screen.getByText('up to date')).toBeTruthy();
    expect(screen.getByText('outdated')).toBeTruthy();
    expect(screen.getByText('and 3 more players, 1 of them on an old version')).toBeTruthy();
    expect(calls.find((c) => c.cmd === 'mods_share_members')?.args).toEqual({
      code: 'K7QM-3XRP',
    });
    fireEvent.click(screen.getByRole('button', { name: 'Remove Ana from the list' }));
    await waitFor(() => {
      expect(screen.queryByText('Ana')).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'mods_share_member_remove')?.args).toEqual({
      code: 'K7QM-3XRP',
      account: ana,
    });
    expect(screen.getByText('Bo')).toBeTruthy();
  });

  it('says when nobody has the pack, and when the list cannot be read', async () => {
    ipc({
      mods_share_check: () => ({ ...check, code: 'K7QM-3XRP' }),
      mods_share_changes: () => null,
      mods_share_members: () => ({ friends: [], othersCurrent: 0, othersOld: 0 }),
    });
    render(<ShareCodeDialog instance={instanceFixture()} onClose={() => undefined} />);
    expect(await screen.findByText(/No one with a launcher account has/)).toBeTruthy();
    cleanup();
    ipc({
      mods_share_check: () => ({ ...check, code: 'K7QM-3XRP' }),
      mods_share_changes: () => null,
      mods_share_members: () => {
        throw new Error('signed out');
      },
    });
    render(<ShareCodeDialog instance={instanceFixture()} onClose={() => undefined} />);
    expect(await screen.findByText(/Couldn’t check who has the pack\. You need/)).toBeTruthy();
  });
});

describe('OpenCodeDialog', () => {
  it('finds a typed code and lists the account’s installations', async () => {
    const calls = ipc({
      mods_shares: () => [{ ...share, code: 'ABCD-EFGH', title: 'Creative' }],
      mods_shared: () => share,
    });
    render(<OpenCodeDialog onClose={() => undefined} onInstance={() => undefined} />);
    expect(await screen.findByText('Creative')).toBeTruthy();
    const find = screen.getByRole<HTMLButtonElement>('button', { name: 'Find' });
    const field = screen.getByLabelText('Code');
    fireEvent.change(field, { target: { value: 'K7QM-3XR0' } });
    expect(find.disabled).toBe(true);
    fireEvent.change(field, { target: { value: ' k7qm 3xrp ' } });
    fireEvent.click(find);
    expect(await screen.findByText(/This code is for Survival/)).toBeTruthy();
    expect(calls.find((c) => c.cmd === 'mods_shared')?.args).toEqual({ code: 'K7QM3XRP' });
  });

  it('looks up a code from a link at once, and installs only on a press', async () => {
    const calls = ipc({
      mods_shares: () => {
        throw new Error('signed out');
      },
      mods_shared: () => share,
    });
    render(
      <OpenCodeDialog
        initialCode="K7QM3XRP"
        onClose={() => undefined}
        onInstance={() => undefined}
      />,
    );
    expect(await screen.findByText(/This code is for Survival/)).toBeTruthy();
    expect(screen.getByText(/Sign in to your launcher account/)).toBeTruthy();
    await waitFor(() => {
      expect(calls.map((c) => c.cmd)).not.toContain('mods_create_pack_instance');
    });
  });

  it('ignores a link code that is not a code', async () => {
    const calls = ipc({ mods_shares: () => [] });
    render(
      <OpenCodeDialog
        initialCode="../etc"
        onClose={() => undefined}
        onInstance={() => undefined}
      />,
    );
    expect(await screen.findByText(/n’t shared any installations/)).toBeTruthy();
    expect(calls.map((c) => c.cmd)).not.toContain('mods_shared');
  });
});
