import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DecorCatalog, DecorItem, FriendInvite, FriendsView } from '../../lib/contracts';
import { BringFriend } from './BringFriend';
import { cameByInvite, forgetCameBy } from './cameBy';
import { InvitedBy } from './InvitedBy';

const INVITE: FriendInvite = {
  code: 'k7qm3xrp',
  link: 'https://fenek.to/i/k7qm3xrp',
  opened: 5,
  joined: 2,
  played: 1,
  rewards: [
    { id: 'invite_friend', need: 1 },
    { id: 'invite_friends_3', need: 3 },
  ],
  guests: [
    { nick: 'Alex', state: 'counted' },
    { nick: 'Kira', state: 'waits' },
  ],
  places: [
    { place: 'whatsapp', opens: true },
    { place: 'kakaotalk', opens: false },
  ],
};
const ME = { id: '00000000-0000-4000-8000-000000000001', nick: 'Steve_2' };
const HOST = { id: '00000000-0000-4000-8000-000000000002', nick: 'Alex', friends: false };

const decor = (id: string, slot: DecorItem['slot'], achievement: string): DecorItem => ({
  id,
  slot,
  unlock: 'reward',
  achievement,
  autoColour: true,
  preview: 'a'.repeat(64),
  model: 'b'.repeat(64),
  slim: null,
  texture: { hash: 'c'.repeat(64), width: 64, height: 64, frames: 1, frameMs: [] },
  slots: null,
  place: null,
  otherHip: null,
});
const CATALOG: DecorCatalog = {
  items: [
    decor('lightning_wings', 'back', 'invite_friend'),
    decor('storm_crown', 'head', 'invite_friends_3'),
  ],
  trophyItems: [],
  trophyForms: { items: {}, rules: [], default: 'charm' },
};
/** The cosmetics' answers, with these opened for the account. */
const cosmetics = (open: string[]) => ({
  skins_decor_catalog: () => CATALOG,
  skins_decor_mine: () => ({ worn: ['scarf'], open, trophies: [] }),
  skins_mine: () => ({ skin: null, cape: null, uploads: null }),
});

function answer(given: Record<string, () => unknown>) {
  const answers: Record<string, () => unknown> = { ...cosmetics([]), ...given };
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    return answers[cmd]?.() ?? null;
  });
  return calls;
}

/** The core rejects with the problem's word, as Tauri does. */
function refuse(problem: string) {
  return () => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw problem;
  };
}

/** The steps counted for the statistics. */
const counted = (calls: { cmd: string; args: unknown }[]) =>
  calls.filter((c) => c.cmd === 'stats_invite').map((c) => (c.args as { step: string }).step);

const writeText = vi.fn<(text: string) => Promise<void>>();

beforeEach(() => {
  writeText.mockReset().mockResolvedValue(undefined);
  vi.stubGlobal('navigator', Object.assign(navigator, { clipboard: { writeText } }));
  window.localStorage.clear();
  forgetCameBy();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('BringFriend', () => {
  it('shows the next reward, tried on before it is earned, and can change the link', async () => {
    answer({
      ...cosmetics([]),
      friends_invite: () => ({ ...INVITE, opened: 0, joined: 0, played: 0, guests: [] }),
    });
    render(<BringFriend missing={null} />);
    expect(await screen.findByText('Lightning wings')).toBeVisible();
    expect(screen.getByText('When your first friend plays')).toBeVisible();
    expect(screen.getByRole('button', { name: 'More' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try on' }));
    const window = await screen.findByRole('dialog', { name: 'Rewards for inviting friends' });
    fireEvent.click(within(window).getByRole('button', { name: /Storm crown/ }));
    expect(within(window).getByRole('button', { name: /Storm crown/ })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(within(window).queryByText('Joined through your link')).toBeNull();
    fireEvent.click(within(window).getByRole('button', { name: 'Copy the invite' }));
    expect(await within(window).findByRole('button', { name: 'Copied' })).toBeVisible();
    expect(writeText.mock.calls[0]?.[0]).toContain(INVITE.link);
  });

  it('says in the rewards window that the invite was not copied, under that reward', async () => {
    answer({ ...cosmetics([]), friends_invite: () => INVITE });
    writeText.mockRejectedValue(new Error('denied'));
    render(<BringFriend missing={null} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Try on' }));
    const window = await screen.findByRole('dialog', { name: 'Rewards for inviting friends' });
    fireEvent.click(within(window).getByRole('button', { name: 'Copy the invite' }));
    expect(await within(window).findByText("Couldn't copy. Try again.")).toBeVisible();
    expect(within(window).queryByRole('button', { name: 'Copied' })).toBeNull();
    fireEvent.click(within(window).getByRole('button', { name: /Storm crown/ }));
    expect(within(window).queryByText("Couldn't copy. Try again.")).toBeNull();
  });

  it('keeps the picked reward when a friend comes', async () => {
    let played = 1;
    mockIPC(
      (cmd) =>
        cmd === 'friends_invite'
          ? { ...INVITE, played, rewards: INVITE.rewards.map((r) => ({ ...r })) }
          : ((cosmetics([]) as Record<string, () => unknown>)[cmd]?.() ?? null),
      { shouldMockEvents: true },
    );
    render(<BringFriend missing={null} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Try on' }));
    const window = await screen.findByRole('dialog', { name: 'Rewards for inviting friends' });
    fireEvent.click(within(window).getByRole('button', { name: /Storm crown/ }));
    played = 2;
    await emit('friends://invite');
    expect(
      await within(window).findByRole('button', { name: /Storm crown.*2 of 3/ }),
    ).toHaveAttribute('aria-pressed', 'true');
  });

  it('puts on what is earned and names who came', async () => {
    const calls = answer({
      ...cosmetics(['lightning_wings']),
      friends_invite: () => INVITE,
      skins_decor_wear: () => ({
        worn: ['scarf', 'lightning_wings'],
        open: ['lightning_wings'],
        trophies: [],
      }),
    });
    render(<BringFriend missing={null} />);
    expect(await screen.findByText('1 of 3 has played')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Rewards' }));
    const window = await screen.findByRole('dialog', { name: 'Rewards for inviting friends' });
    const rows = within(window).getAllByRole('listitem');
    expect(rows.map((row) => row.textContent)).toEqual(['AlexPlayed', "KiraHasn't played yet"]);
    expect(within(window).queryByRole('button', { name: /^Show all/ })).toBeNull();
    fireEvent.click(within(window).getByRole('button', { name: 'Put on' }));
    expect(await within(window).findByRole('button', { name: 'Wearing' })).toBeDisabled();
    expect(calls.find((c) => c.cmd === 'skins_decor_wear')?.args).toMatchObject({
      ids: ['lightning_wings'],
    });
  });

  it('folds many friends into a list of their own', async () => {
    const guests = Array.from({ length: 24 }, (_, i) => ({
      nick: `Guest_${String(i)}`,
      state: 'known' as const,
    }));
    answer({ ...cosmetics([]), friends_invite: () => ({ ...INVITE, joined: 24, guests }) });
    render(<BringFriend missing={null} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Try on' }));
    const window = await screen.findByRole('dialog', { name: 'Rewards for inviting friends' });
    expect(within(window).getAllByRole('listitem')).toHaveLength(3);
    fireEvent.click(within(window).getByRole('button', { name: 'Show all (24)' }));
    const all = await screen.findByRole('dialog', { name: 'Joined through your link' });
    expect(within(all).getAllByRole('listitem')).toHaveLength(24);
  });

  it('opens a messenger with the message, or copies it where none opens', async () => {
    const calls = answer({ friends_invite: () => INVITE });
    render(<BringFriend missing="Nobody_42" />);
    expect(screen.getByText(/Nobody_42/)).toBeVisible();
    fireEvent.click(await screen.findByRole('button', { name: 'WhatsApp' }));
    const sent = calls.find((c) => c.cmd === 'friends_invite_send')?.args as { text: string };
    expect(sent).toMatchObject({ code: INVITE.code, place: 'whatsapp' });
    expect(sent.text).toContain(INVITE.link);
    expect(writeText).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'KakaoTalk' }));
    expect(
      await screen.findByText(/Paste it into your chat with your friend in KakaoTalk/),
    ).toBeVisible();
    expect(writeText.mock.calls[0]?.[0]).toContain(INVITE.link);
    expect(counted(calls).sort()).toEqual(['kakaotalk', 'shown', 'whatsapp']);
  });

  it('shows the link as a QR code', async () => {
    answer({ friends_invite: () => INVITE });
    render(<BringFriend missing={null} />);
    const button = await screen.findByRole('button', { name: 'QR code' });
    await waitFor(() => {
      expect(button).toBeEnabled();
    });
    fireEvent.click(button);
    expect(screen.getByRole('img', { name: 'QR code' })).toHaveAttribute(
      'src',
      expect.stringMatching(/^data:image\/svg\+xml;/),
    );
  });

  it('changes the link from the menu', async () => {
    const calls = answer({ friends_invite: () => INVITE });
    render(<BringFriend missing={null} />);
    fireEvent.click(await screen.findByRole('button', { name: 'More' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Change the link' }));
    expect(await screen.findByText(/The old one no longer works/)).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'friends_invite').map((c) => c.args)).toEqual([
      { renew: false },
      { renew: true },
    ]);
  });

  it('changes the link once at a time', async () => {
    const calls = answer({ friends_invite: () => INVITE });
    render(<BringFriend missing={null} />);
    const more = await screen.findByRole('button', { name: 'More' });
    const waiting: ((invite: FriendInvite) => void)[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      // What else the window asks for may come late, and must not take the link's place.
      return new Promise((done) => {
        if (cmd === 'friends_invite') waiting.push(done);
      });
    });
    for (let i = 0; i < 2; i++) {
      fireEvent.click(more);
      fireEvent.click(await screen.findByRole('menuitem', { name: 'Change the link' }));
    }
    expect(calls.filter((c) => c.cmd === 'friends_invite')).toHaveLength(2);
    waiting[0]?.({ ...INVITE, link: 'https://fenek.to/i/22222222' });
    expect(await screen.findByText('fenek.to/i/22222222')).toBeVisible();
  });

  it('says when the link did not come and asks again', async () => {
    let up = false;
    answer({ friends_invite: () => (up ? INVITE : refuse('network')()) });
    render(<BringFriend missing={null} />);
    const again = await screen.findByRole('button', { name: 'Try again' });
    up = true;
    fireEvent.click(again);
    expect(await screen.findByRole('button', { name: 'WhatsApp' })).toBeVisible();
  });
});

const view = (overrides: Partial<FriendsView> = {}): FriendsView => ({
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
});

describe('InvitedBy', () => {
  it('waits for the sign-in, then makes them friends once', async () => {
    const calls = answer({ friends_invite_look: () => HOST });
    cameByInvite(INVITE.code);
    const onSignIn = vi.fn();
    const { rerender } = render(
      <InvitedBy view={view({ signedIn: false, me: null })} onSignIn={onSignIn} />,
    );
    expect(onSignIn).toHaveBeenCalledOnce();
    expect(calls).toEqual([]);
    rerender(<InvitedBy view={view()} onSignIn={onSignIn} />);
    const dialog = await screen.findByRole('dialog', { name: /Alex/ });
    expect(dialog).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Add friend' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'friends_invite_join')?.args).toEqual({ code: INVITE.code });
    expect(window.localStorage.getItem('friends.cameBy')).toBeNull();
    expect(counted(calls)).toEqual(['asked', 'added']);
  });

  it('opens the friends sheet while the email is not confirmed', () => {
    const calls = answer({});
    cameByInvite(INVITE.code);
    const onSignIn = vi.fn();
    render(
      <InvitedBy view={view({ me: null, problem: 'email_not_confirmed' })} onSignIn={onSignIn} />,
    );
    expect(onSignIn).toHaveBeenCalledOnce();
    expect(calls).toEqual([]);
    expect(window.localStorage.getItem('friends.cameBy')).not.toBeNull();
  });

  it('forgets an invite that was turned down', async () => {
    const calls = answer({ friends_invite_look: () => HOST });
    cameByInvite(INVITE.code);
    render(<InvitedBy view={view()} onSignIn={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(window.localStorage.getItem('friends.cameBy')).toBeNull();
    expect(counted(calls)).toEqual(['asked', 'declined']);
  });

  it('says when the invite is no longer there and forgets it', async () => {
    answer({ friends_invite_look: refuse('no_such_invite') });
    cameByInvite(INVITE.code);
    render(<InvitedBy view={view()} onSignIn={vi.fn()} />);
    expect(await screen.findByText(/no longer works/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(window.localStorage.getItem('friends.cameBy')).toBeNull();
  });

  it('keeps the invite when there is no connection', async () => {
    answer({ friends_invite_look: refuse('network') });
    cameByInvite(INVITE.code);
    render(<InvitedBy view={view()} onSignIn={vi.fn()} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Got it' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(window.localStorage.getItem('friends.cameBy')).not.toBeNull();
  });

  it('counts no refusal when adding did not work, and asks again if it may', async () => {
    for (const [problem, kept] of [
      ['network', true],
      ['limit', true],
      ['no_such_invite', false],
    ] as const) {
      const calls = answer({
        friends_invite_look: () => HOST,
        friends_invite_join: refuse(problem),
      });
      cameByInvite(INVITE.code);
      const { unmount } = render(<InvitedBy view={view()} onSignIn={vi.fn()} />);
      fireEvent.click(await screen.findByRole('button', { name: 'Add friend' }));
      await screen.findByRole('alert');
      fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(window.localStorage.getItem('friends.cameBy') !== null).toBe(kept);
      expect(counted(calls)).toEqual(['asked']);
      unmount();
    }
  });

  it('takes no junk, and nothing old', () => {
    const calls = answer({});
    cameByInvite('../../x');
    expect(window.localStorage.getItem('friends.cameBy')).toBeNull();
    for (const kept of ['{', '7', '{"code":"<b>","at":1}', `{"code":"${INVITE.code}","at":1}`]) {
      window.localStorage.setItem('friends.cameBy', kept);
      forgetCameBy();
      const { unmount } = render(<InvitedBy view={view()} onSignIn={vi.fn()} />);
      unmount();
    }
    expect(calls).toEqual([]);
  });
});
