import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { FriendsView, ModsPublishCheck } from '../../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../../test/fixtures';
import { forgetFriendsView } from '../../friends/useFriends';
import { SharePage } from './SharePage';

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

const check: ModsPublishCheck = {
  check: {
    linked: 3,
    linkedPaths: ['mods/sodium.jar', 'mods/iris.jar', 'resourcepacks/fresh.zip'],
    own: ['mods/super-sword.jar'],
    bundled: 12,
    bytes: 40_000,
    missing: [],
    refused: ['kubejs/server_scripts/main.js'],
    tooBig: [],
    published: null,
  },
  pack: null,
  code: null,
  who: null,
  nextForAll: '1.0.0',
  nextForCode: '1.0.0',
  name: 'Survival',
  author: null,
};

const base: Answers = {
  mods_content: () => ({
    items: [
      { path: 'mods/sodium.jar', title: 'Sodium', icon: null },
      { path: 'mods/iris.jar', title: 'Iris Shaders', icon: null },
    ],
    worlds: [],
    pack: null,
  }),
  instance_saves: () => ({
    worlds: [
      {
        folder: 'Island',
        name: 'Kira Island',
        mode: 'survival',
        playedTicks: null,
        lastPlayed: null,
        icon: null,
      },
    ],
    total: 1,
    quickPlay: true,
    sync: {},
  }),
  mods_share_changes: () => null,
  mods_publish_check: () => check,
  mods_share_looks: () => [{ path: 'mods/super-sword.jar', title: 'Super Sword', picture: null }],
  mods_share_members: () => ({ friends: [], othersCurrent: 0, othersOld: 0 }),
  'plugin:event|listen': () => 1,
  'plugin:event|unlisten': () => null,
};

const signedIn = {
  ...snapshotFixture().account.launcherAccount,
  id: 'acct-1',
  nick: 'Kira',
};

function page(signedOut = false) {
  render(
    <SharePage
      instance={instanceFixture({ displayName: 'Survival' })}
      nick={signedOut ? null : 'Kira'}
      account={signedOut ? snapshotFixture().account.launcherAccount : signedIn}
      onBack={() => undefined}
      onOpen={() => undefined}
    />,
  );
}

afterEach(() => {
  cleanup();
  forgetFriendsView();
});

describe('SharePage', () => {
  it('shows what goes, with the player’s own mods and what is left out, filled in by Fenek', async () => {
    ipc(base);
    page();
    expect(await screen.findByText('Mods · 2')).toBeTruthy();
    expect(screen.getByText('Your mods · 1')).toBeTruthy();
    expect(screen.getByText('Resource packs · 1')).toBeTruthy();
    expect(screen.getByText('Left out: 1 file')).toBeTruthy();
    expect(screen.getByText('A Minecraft 1.21.1 pack with 3 mods.')).toBeTruthy();
    expect(screen.getByText('Fenek filled it all in')).toBeTruthy();
    expect(screen.getByText('Kira')).toBeTruthy();
  });

  it('asks a signed-out player to sign in in place of the share button', async () => {
    ipc(base);
    page(true);
    expect(await screen.findByText('Mods · 2')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Sign in to share' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Share' })).toBeNull();
  });

  it('shares with friends by a code, with the ticked worlds and the words the player changed', async () => {
    const calls = ipc({
      ...base,
      mods_publish: () => ({
        outcome: 'published',
        projectId: '00000000-0000-4000-8000-000000000001',
        slug: '',
        versionId: '00000000-0000-4000-8000-000000000010',
        code: 'K7QM-3XRP',
      }),
    });
    page();
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Kira Island' }));
    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Sky and Magic' } });
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(screen.getByText('You changed the page')).toBeTruthy();
    const go = screen.getByRole<HTMLButtonElement>('button', { name: 'Share' });
    await waitFor(() => {
      expect(go.disabled).toBe(false);
    });
    fireEvent.click(go);
    expect(await screen.findByText('Your pack is ready!')).toBeTruthy();
    expect(screen.getByText('K7QM-3XRP')).toBeTruthy();
    const sent = calls.find((c) => c.cmd === 'mods_publish')?.args.payload as Record<
      string,
      unknown
    >;
    expect(sent.who).toBe('friends');
    expect(sent.asNew).toBe(false);
    const form = sent.form as Record<string, unknown>;
    expect(form.title).toBe('Sky and Magic');
    expect(form.version).toBe('1.0.0');
    expect(form.choice).toEqual({ worlds: true, options: false, saves: ['Island'] });
  });

  it('updates the pack in the catalog for everyone, with its next version and what changed', async () => {
    const calls = ipc({
      ...base,
      mods_publish_check: () => ({
        ...check,
        who: 'all',
        nextForAll: '1.0.3',
        pack: {
          id: '00000000-0000-4000-8000-000000000001',
          slug: 'sky',
          title: 'Sky and Magic',
          status: 'ready',
          versions: 3,
          latest: '1.0.2',
          icon: 'https://example.com/sky.png',
        },
        words: { summary: 'Floating islands.', body: 'My own long words.' },
      }),
      mods_share_changes: () => ({
        game: null,
        loader: null,
        added: [{ title: 'Iris', icon: null, from: null, to: '1.8.0' }],
        updated: [{ title: 'Sodium', icon: null, from: '0.6.13', to: '0.6.14' }],
        removed: [{ title: 'Cupboard', icon: null, from: null, to: null }],
        addedCount: 1,
        updatedCount: 1,
        removedCount: 1,
      }),
      mods_publish: () => ({
        outcome: 'published',
        projectId: '00000000-0000-4000-8000-000000000001',
        slug: 'sky',
        versionId: '00000000-0000-4000-8000-000000000011',
        code: null,
      }),
    });
    page();
    expect(await screen.findByRole('heading', { name: 'Update a modpack' })).toBeTruthy();
    expect(screen.getByText('Sky and Magic')).toBeTruthy();
    const go = screen.getByRole<HTMLButtonElement>('button', { name: 'Update for everyone' });
    await waitFor(() => {
      expect(go.disabled).toBe(false);
    });
    fireEvent.click(go);
    expect(await screen.findByText('Your pack is in the catalog!')).toBeTruthy();
    const sent = calls.find((c) => c.cmd === 'mods_publish')?.args.payload as Record<
      string,
      unknown
    >;
    expect(sent.who).toBe('all');
    expect((sent.form as Record<string, unknown>).version).toBe('1.0.3');
    // Compared with everyone's pack, not with a code's.
    expect(calls.filter((c) => c.cmd === 'mods_share_changes').at(-1)?.args.listed).toBe(true);
    expect((sent.form as Record<string, unknown>).changes).toBe(
      'Added: Iris 1.8.0\nUpdated: Sodium 0.6.13 → 0.6.14\nRemoved: Cupboard',
    );
    // The page's own words and picture stay: none of Fenek's take their place.
    expect((sent.form as Record<string, unknown>).summary).toBe('Floating islands.');
    expect((sent.form as Record<string, unknown>).body).toBe('My own long words.');
    expect(sent.picture).toBeNull();
  });

  it('names the mods that can’t go and does not share', async () => {
    ipc({
      ...base,
      mods_publish_check: () => ({
        ...check,
        check: { ...check.check, missing: ['mods/extra/deep.jar'] },
      }),
    });
    page();
    expect(await screen.findByText('mods/extra/deep.jar')).toBeTruthy();
    expect(screen.getByText('These mods can’t go yet')).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Share' }).disabled).toBe(true);
  });

  it('says in Fenek’s words why the catalog refused one of the player’s own mods', async () => {
    ipc({
      ...base,
      mods_publish: () => ({
        outcome: 'ownRefused',
        file: 'mods/super-sword.jar',
        title: 'Super Sword',
        code: 'template_id',
        paths: ['examplemod'],
      }),
    });
    page();
    const go = await screen.findByRole<HTMLButtonElement>('button', { name: 'Share' });
    await waitFor(() => {
      expect(go.disabled).toBe(false);
    });
    fireEvent.click(go);
    expect(await screen.findByText('Fenek couldn’t send your mod "Super Sword".')).toBeTruthy();
  });

  it('shows what friends get and who installed it when the pack has a code', async () => {
    ipc({
      ...base,
      mods_publish_check: () => ({ ...check, code: 'K7QM-3XRP', who: 'link' }),
      mods_share_changes: () => ({
        game: null,
        loader: { from: 'Fabric 0.16.9', to: 'Fabric 0.16.10' },
        added: [{ title: 'Iris', icon: null, from: null, to: '1.8.0' }],
        updated: [],
        removed: [],
        addedCount: 1,
        updatedCount: 0,
        removedCount: 0,
      }),
      mods_share_members: () => ({
        friends: [{ id: '0190a000-0000-7000-8000-000000000002', nick: 'Ana', current: false }],
        othersCurrent: 0,
        othersOld: 0,
      }),
    });
    page();
    expect(await screen.findByRole('heading', { name: 'What changed' })).toBeTruthy();
    expect(screen.getByText('Fabric 0.16.9 → Fabric 0.16.10')).toBeTruthy();
    expect(await screen.findByText('Ana')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Update for everyone' })).toBeTruthy();
  });

  it('shows the code’s history and brings an earlier version back for everyone', async () => {
    const v = (n: number) => `0000000${String(n)}-0000-0000-0000-000000000000`;
    const changes = (added: number) => ({
      game: null,
      loader: null,
      added: [],
      updated: [],
      removed: [],
      addedCount: added,
      updatedCount: 0,
      removedCount: 0,
      yours: [],
    });
    let current = v(3);
    const calls = ipc({
      ...base,
      mods_publish_check: () => ({ ...check, code: 'K7QM-3XRP', who: 'link' }),
      mods_share_history: () => ({
        version: current,
        next: '1.4',
        steps: [
          ...(current === v(4)
            ? [
                {
                  version: v(4),
                  number: '1.4',
                  mine: true,
                  nick: null,
                  at: 4,
                  restoredFrom: '1.1',
                  current: true,
                },
              ]
            : []),
          {
            version: v(3),
            number: '1.3',
            mine: false,
            nick: 'Max',
            at: 3,
            restoredFrom: null,
            current: current === v(3),
          },
          {
            version: v(2),
            number: '1.2',
            mine: true,
            nick: null,
            at: 2,
            restoredFrom: null,
            current: false,
          },
          {
            version: v(1),
            number: '1.1',
            mine: false,
            nick: null,
            at: 1,
            restoredFrom: null,
            current: false,
          },
        ],
      }),
      mods_versions_changes: (args) => changes(args.after === v(3) ? 2 : 1),
      mods_share_restore: () => {
        current = v(4);
        return { outcome: 'done', version: v(4), number: '1.4' };
      },
    });
    page();
    expect(await screen.findByRole('heading', { name: 'History' })).toBeTruthy();
    expect(screen.getByText('Max')).toBeTruthy();
    expect(screen.getByText('everyone has it')).toBeTruthy();
    expect(await screen.findByText('+2')).toBeTruthy();
    // A press on a row lists what that version changed.
    const row = screen.getByRole('button', { name: /Max/ });
    expect(row.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(row);
    expect(row.getAttribute('aria-expanded')).toBe('true');
    // A friend no longer named is still shown, without an account.
    expect(screen.getByText('A former co-author')).toBeTruthy();
    const back = screen.getAllByRole('button', { name: 'Bring back' });
    expect(back).toHaveLength(2);
    fireEvent.click(back[1] as HTMLElement);
    const dialog = await screen.findByRole('dialog', { name: 'Bring 1.1 back for everyone?' });
    expect(within(dialog).getByText(/as update 1\.4/)).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Bring back for everyone' }));
    expect(await screen.findByText('Version 1.1 is back for everyone as 1.4.')).toBeTruthy();
    const restore = calls.find((c) => c.cmd === 'mods_share_restore');
    expect(restore?.args).toEqual({ code: 'K7QM-3XRP', version: v(1), base: v(3) });
    expect(await screen.findByText('brought back 1.1')).toBeTruthy();
  });

  it('lists who changes the pack and lets the owner add and remove co-authors', async () => {
    const owner = { id: 'acct-1', nick: 'Kira', mine: true };
    const max = { id: 'acct-2', nick: 'Max', mine: false };
    const calls = ipc({
      ...base,
      mods_publish_check: () => ({ ...check, code: 'K7QM-3XRP', who: 'link' }),
      mods_share_authors: () => ({ me: 'owner', owner, authors: [max], most: 5 }),
      mods_share_members: () => ({
        friends: [
          { id: 'acct-2', nick: 'Max', current: true },
          { id: 'acct-3', nick: 'Tim', current: true },
          { id: 'acct-4', nick: 'Nika', current: false },
        ],
        othersCurrent: 0,
        othersOld: 0,
      }),
      mods_share_author_add: (args) => (args.account === 'acct-4' ? 'notInstalled' : 'added'),
      mods_share_author_remove: () => null,
    });
    page();
    expect(await screen.findByRole('heading', { name: 'Who can edit the pack' })).toBeTruthy();
    expect(screen.getByText('Creator')).toBeTruthy();
    expect(screen.getByText('Co-author')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Add a co-author' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a co-author' });
    // Friends already co-authors are not offered again.
    expect(within(dialog).queryByText('Max')).toBeNull();
    expect(within(dialog).getByText('has an older version')).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /Tim/ }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: /Nika/ }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Make co-author' }));
    expect(await within(dialog).findByText(/Nika doesn't have the pack anymore/)).toBeTruthy();
    const adds = calls.filter((c) => c.cmd === 'mods_share_author_add').map((c) => c.args);
    expect(adds).toEqual([
      { code: 'K7QM-3XRP', account: 'acct-3' },
      { code: 'K7QM-3XRP', account: 'acct-4' },
    ]);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(screen.getAllByText('Co-author')).toHaveLength(2);
    });
    fireEvent.click(screen.getByRole('button', { name: 'More: Max' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove as co-author' }));
    await waitFor(() => {
      expect(screen.getAllByText('Co-author')).toHaveLength(1);
    });
    const removed = calls.find((c) => c.cmd === 'mods_share_author_remove');
    expect(removed?.args).toEqual({ code: 'K7QM-3XRP', account: 'acct-2' });
  });

  it('lets a co-author update the owner’s code only on top of its newest version', async () => {
    const step = {
      version: '00000006-0000-0000-0000-000000000000',
      number: '1.6',
      mine: false,
      nick: 'Max',
      at: 6,
      restoredFrom: null,
      current: true,
    };
    let behind: typeof step | null = null;
    const calls = ipc({
      ...base,
      mods_share_changes: () => ({
        game: null,
        loader: null,
        added: [],
        updated: [],
        removed: [],
        addedCount: 1,
        updatedCount: 0,
        removedCount: 0,
        yours: [],
      }),
      mods_publish_check: () => ({
        ...check,
        check: { ...check.check, own: [], refused: [] },
        code: 'K7QM-3XRP',
        who: 'link',
        nextForCode: '1.7',
        author: { behind, next: '1.7' },
      }),
      mods_publish: () => {
        behind = step;
        return { outcome: 'behind', version: step.version };
      },
      mods_pack_newest: () => ({ state: 'latest' }),
    });
    page();
    expect(await screen.findByText('Co-author')).toBeTruthy();
    // The owner chose who gets it: no choice, only the new number.
    expect(screen.queryByRole('radio', { name: /Friends/ })).toBeNull();
    expect(screen.getByText('New version')).toBeTruthy();
    const go = await screen.findByRole('button', { name: 'Update for everyone' });
    await waitFor(() => {
      expect((go as HTMLButtonElement).disabled).toBe(false);
    });
    fireEvent.click(go);
    // Someone else updated first: who, and "Take" in place of the update.
    expect(await screen.findByText('Max has already updated the pack to 1.6.')).toBeTruthy();
    expect((go as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Get 1.6' }));
    expect(await screen.findByText(/Couldn't get the new version/)).toBeTruthy();
    expect(calls.filter((c) => c.cmd === 'mods_publish')).toHaveLength(1);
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
      ...base,
      mods_publish: () => ({
        outcome: 'published',
        projectId: '00000000-0000-4000-8000-000000000001',
        slug: '',
        versionId: '00000000-0000-4000-8000-000000000010',
        code: 'K7QM-3XRP',
      }),
      friends_state: () => view,
      friends_open_direct: (a) => `room-of-${String(a.id)}`,
      friends_send_pack: (a) => ({ id: 1, room: a.room, sender: '', body: '', created: 0 }),
      skins_heads: () => ({}),
    });
    page();
    const go = await screen.findByRole<HTMLButtonElement>('button', { name: 'Share' });
    await waitFor(() => {
      expect(go.disabled).toBe(false);
    });
    fireEvent.click(go);
    fireEvent.click(await screen.findByRole('button', { name: 'Invite friends' }));
    const window = screen.getByRole('dialog', { name: 'Invite to the pack' });
    fireEvent.click(await within(window).findByRole('button', { name: 'Invite Kira_Mine' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'friends_send_pack').map((c) => c.args)).toEqual([
        { room: `room-of-${kira.id}`, code: 'K7QM3XRP' },
      ]);
    });
  });
});
