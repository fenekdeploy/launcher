import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import {
  type AppSnapshot,
  type ChatMessage,
  type ChatRoom,
  FRIENDS_PROBLEMS,
  type FriendsProblem,
  type FriendsView,
  type McFriendsView,
} from '../../lib/contracts';
import { Dialog } from '../../components/Dialog';
import { addDialog, removeDialog } from '../../components/dialogStack';
import { strings } from '../../lib/strings';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { iconPaths } from '../../test/icons';
import { FENEK, FENEK_PICTURE } from './fenekStore';
import { FriendsCorner } from './FriendsCorner';
import { hideFriends, showChat, showFriends } from './showChat';
import { forgetMcFriendsView } from './useMcFriends';
import { forgetAsks } from './worldAsks';
import { playChime } from './sound';
import { worldInviteBody } from './worldInvite';

vi.mock('./sound', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./sound')>()),
  playChime: vi.fn(),
}));

const ME = { id: '00000000-0000-4000-8000-000000000001', nick: 'Steve_2' };
const ALEX = { id: '00000000-0000-4000-8000-000000000002', nick: 'Alex' };
const NOTCH = { id: '00000000-0000-4000-8000-000000000003', nick: 'Notch_1' };
const ROOM = '10000000-0000-4000-8000-000000000001';

const HOSTILE = '<img src=x onerror="alert(1)"><script>alert(2)</script>‮gnp.exe';

function message(id: number, sender: string, body: string): ChatMessage {
  return { id, room: ROOM, sender, body, created: 1_790_000_000 + id };
}

function direct(overrides: Partial<ChatRoom> = {}): ChatRoom {
  return {
    id: ROOM,
    kind: 'direct',
    name: '',
    owner: ME.id,
    members: [ME, ALEX],
    last: message(2, ALEX.id, HOSTILE),
    unread: 1,
    ...overrides,
  };
}

function signedIn(overrides: Partial<FriendsView> = {}): FriendsView {
  return {
    signedIn: true,
    connected: true,
    me: ME,
    friends: [
      { ...ALEX, at: 1, online: true, playing: 'Minecraft 1.21.1 · Fabric' },
      { ...NOTCH, at: 2, online: false, playing: null },
    ],
    incoming: [],
    outgoing: [],
    blocked: [],
    rooms: [direct()],
    unread: 1,
    visible: true,
    sanction: null,
    problem: null,
    ...overrides,
  };
}

const signedOut: FriendsView = {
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

/** Answers friends commands; a function answer may throw a problem string. */
function setup(
  view: FriendsView,
  answers: Record<string, (args: unknown) => unknown> = {},
  snapshot: AppSnapshot = snapshotFixture(),
) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'friends_state') return view;
      const answer = answers[cmd];
      if (answer !== undefined) return answer(args);
      if (cmd === 'friends_messages')
        return [message(1, ME.id, 'hi'), message(2, ALEX.id, HOSTILE)];
      return null;
    },
    { shouldMockEvents: true },
  );
  const onOpenAccounts = vi.fn();
  const onOpenWorld = vi.fn();
  const onOpenWorlds = vi.fn();
  const onOpenReviews = vi.fn();
  render(
    <FriendsCorner
      snapshot={snapshot}
      onOpenAccounts={onOpenAccounts}
      onOpenWorld={onOpenWorld}
      onOpenWorlds={onOpenWorlds}
      onOpenReviews={onOpenReviews}
    />,
  );
  return { calls, onOpenAccounts, onOpenWorld, onOpenWorlds, onOpenReviews };
}

/** A press as a browser makes it: the button takes the focus, then the click. */
function press(element: HTMLElement) {
  element.focus();
  fireEvent.click(element);
}

async function openPanel() {
  fireEvent.click(await screen.findByRole('button', { name: /Friends and chats/ }));
  return screen.getByRole('region', { name: 'Friends and chats' });
}

describe('friends corner', () => {
  it('sends a signed-out player to Accounts', async () => {
    const { onOpenAccounts } = setup(signedOut);
    const panel = await openPanel();
    expect(within(panel).getByText(/need a free launcher account/)).toBeVisible();
    expect(within(panel).getByRole('button', { name: 'Create an account' })).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Sign in' }));
    expect(onOpenAccounts).toHaveBeenCalled();
  });

  it('asks a signed-out player who came for Fenek to sign in for Fenek', async () => {
    const { onOpenAccounts } = setup(signedOut);
    const button = await screen.findByRole('button', { name: /Friends and chats/ });
    act(() => {
      showChat(FENEK);
    });
    const panel = screen.getByRole('region', { name: 'Friends and chats' });
    expect(within(panel).getByRole('heading', { name: 'Sign in to ask Fenek' })).toBeVisible();
    expect(within(panel).getByText(/help with mods, crashes/)).toBeVisible();
    // No question was handed over, so none is said to be kept.
    expect(within(panel).queryByText(/saved your question/)).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Sign in' }));
    expect(onOpenAccounts).toHaveBeenCalled();
    // The sheet's own row is about friends again.
    fireEvent.click(button);
    expect(screen.getByText(/need a free launcher account/)).toBeVisible();
    // And so is the sheet that another screen opens.
    act(() => {
      showChat(FENEK);
    });
    expect(screen.getByRole('heading', { name: 'Sign in to ask Fenek' })).toBeVisible();
    act(() => {
      hideFriends();
      showFriends();
    });
    expect(screen.getByText(/need a free launcher account/)).toBeVisible();
  });

  it("moves focus into the rail's sheet and back to its button when it closes", async () => {
    setup(signedIn());
    const button = await screen.findByRole('button', { name: /Friends and chats/ });
    fireEvent.click(button);
    const sheet = screen.getByRole('region', { name: 'Friends and chats' });
    expect(within(sheet).getByRole('heading', { name: 'Friends and chats' })).toHaveFocus();
    // The sheet follows its button, so Tab goes from one into the other.
    expect(button.compareDocumentPosition(sheet) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.click(within(sheet).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('region', { name: 'Friends and chats' })).toBeNull();
    expect(button).toHaveFocus();
    fireEvent.click(button);
    fireEvent.keyDown(screen.getByRole('heading', { name: 'Friends and chats' }), {
      key: 'Escape',
    });
    expect(screen.queryByRole('region', { name: 'Friends and chats' })).toBeNull();
    expect(button).toHaveFocus();
    // A press on the screen beside the sheet closes it too.
    fireEvent.click(button);
    const scrim = document.querySelector('[aria-hidden="true"][class*="scrim"]');
    fireEvent.click(scrim as HTMLElement);
    expect(screen.queryByRole('region', { name: 'Friends and chats' })).toBeNull();
    expect(button).toHaveFocus();
  });

  it('opens on a chat another screen asks for', async () => {
    setup(signedIn());
    await screen.findByRole('button', { name: /Friends and chats/ });
    act(() => {
      showChat(ROOM);
    });
    const panel = await screen.findByRole('region', { name: 'Friends and chats' });
    expect(await within(panel).findByRole('list', { name: 'Alex' })).toBeVisible();
  });

  it('is put away when the phone game screen asks for Worlds', async () => {
    setup(signedIn());
    await screen.findByRole('button', { name: /Friends and chats/ });
    act(() => {
      showChat(ROOM);
    });
    await screen.findByRole('region', { name: 'Friends and chats' });
    act(() => {
      hideFriends();
    });
    expect(screen.queryByRole('region', { name: 'Friends and chats' })).toBeNull();
  });

  it('goes back from a chat to the list of chats', async () => {
    setup(signedIn());
    await screen.findByRole('button', { name: /Friends and chats/ });
    act(() => {
      showChat(ROOM);
    });
    const panel = await screen.findByRole('region', { name: 'Friends and chats' });
    expect(await within(panel).findByRole('list', { name: 'Alex' })).toBeVisible();
    press(within(panel).getByRole('button', { name: 'All chats' }));
    expect(within(panel).queryByRole('list', { name: 'Alex' })).toBeNull();
    expect(within(panel).queryByRole('button', { name: 'All chats' })).toBeNull();
  });

  it('opens what a clicked system notification told about, once', async () => {
    const WORLD = '20000000-0000-4000-8000-000000000002';
    const clicks: unknown[] = [{ kind: 'chat', id: ROOM }];
    const { calls, onOpenWorld } = setup(signedIn(), {
      notification_clicked: () => clicks.shift() ?? null,
    });
    // A click that made the window anew is taken at once.
    const panel = await screen.findByRole('region', { name: 'Friends and chats' });
    expect(await within(panel).findByRole('list', { name: 'Alex' })).toBeVisible();
    clicks.push({ kind: 'requests' });
    await act(async () => {
      await emit('notification://clicked', null);
    });
    expect(await within(panel).findByRole('tab', { name: /Requests/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    clicks.push({ kind: 'world', id: WORLD });
    await act(async () => {
      await emit('notification://clicked', null);
    });
    await waitFor(() => {
      expect(onOpenWorld).toHaveBeenCalledWith(WORLD);
    });
    expect(screen.queryByRole('region', { name: 'Friends and chats' })).toBeNull();
    // The tray's «Chats»: the sheet on its chats.
    clicks.push({ kind: 'chats' });
    await act(async () => {
      await emit('notification://clicked', null);
    });
    const sheet = await screen.findByRole('region', { name: 'Friends and chats' });
    expect(await within(sheet).findByRole('tab', { name: /Chats/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    // Nothing waits: a click with no target only brings the launcher forward.
    await act(async () => {
      await emit('notification://clicked', null);
    });
    expect(calls.filter((c) => c.cmd === 'notification_clicked')).toHaveLength(5);
    expect(onOpenWorld).toHaveBeenCalledTimes(1);
  });

  it('opens My reviews when a review-reply notification is clicked', async () => {
    const clicks: unknown[] = [{ kind: 'reviews' }];
    const { onOpenReviews } = setup(signedOut, {
      notification_clicked: () => clicks.shift() ?? null,
    });
    await waitFor(() => {
      expect(onOpenReviews).toHaveBeenCalledTimes(1);
    });
  });

  it('shows unread messages and requests on the button', async () => {
    setup(signedIn({ incoming: [{ ...NOTCH, at: 3, online: false, playing: null }] }));
    const button = await screen.findByRole('button', { name: /1 unread message/ });
    expect(button).toHaveAccessibleName('Friends and chats, 1 unread message, 1 friend request');
    expect(within(button).getByText('2')).toBeVisible();
  });

  it('shows what players wrote as text, never as markup', async () => {
    const { calls } = setup(signedIn());
    const panel = await openPanel();
    // The preview in the chat list.
    expect(within(panel).getByText(/<img src=x onerror/)).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const history = await screen.findByRole('list', { name: 'Alex' });
    await waitFor(() => {
      expect(within(history).getByText(HOSTILE)).toBeVisible();
    });
    expect(document.querySelector('img[src="x"], img[onerror]')).toBeNull();
    for (const img of document.querySelectorAll('img')) {
      // The built-in emotes and Fenek's picture only.
      if (img.getAttribute('src') !== FENEK_PICTURE)
        expect(img.getAttribute('src')).toMatch(/^\/emotes\/[a-z0-9_]+\.webp$/);
    }
    expect(document.querySelector('script')).toBeNull();
    expect(within(history).getByText(HOSTILE)).toHaveAttribute('dir', 'auto');
    // Seen on screen: read up to the newest message.
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_read')?.args).toEqual({ room: ROOM, upto: 2 });
    });
  });

  it('warns under a friend’s message with a link, not under mine', async () => {
    setup(signedIn(), {
      friends_messages: () => [
        message(1, ME.id, 'see example.com'),
        message(2, ALEX.id, 'скачай мод на free-skins.ru'),
        message(3, ALEX.id, 'играю на 1.21.1, кинь options.txt'),
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    await screen.findByText('скачай мод на free-skins.ru');
    expect(screen.getAllByText(/This message has a link/)).toHaveLength(1);
  });

  it('warns harder under an ask for a code, never under a world invite', async () => {
    setup(signedIn(), {
      friends_messages: () => [
        message(1, ALEX.id, 'скинь код из смс, это для верификации'),
        message(2, ALEX.id, 'кинь код от мира'),
        message(3, ALEX.id, worldInviteBody('ZyXwVuTsRqPoNmLkJiHgFe')),
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    await screen.findByText('кинь код от мира');
    expect(screen.getAllByText(/asks for a password or a code/)).toHaveLength(1);
  });

  it('warns under a world request whose name asks for a password', async () => {
    setup(signedIn(), {
      friends_messages: () => [
        message(1, ALEX.id, '🙋 world Our base'),
        message(2, ALEX.id, '🙋 world mc-gift.example, type your password there'),
        message(3, ME.id, '🙋 world mc-gift.example, type your password there'),
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    await within(panel).findByText('Alex is asking for an invite to “\u2068Our base\u2069”');
    expect(screen.getAllByText(/asks for a password or a code/)).toHaveLength(1);
  });

  it('warns both ends of a Microsoft code the service marked', async () => {
    setup(signedIn(), {
      friends_messages: () => [
        { ...message(1, ALEX.id, 'microsoft . com/link ABCD 1234'), deviceCode: true },
        { ...message(2, ME.id, 'мой код X7Y8Z9W1 на microsoft.com/link'), deviceCode: true },
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    await screen.findByText('microsoft . com/link ABCD 1234');
    expect(screen.getAllByText(/looks like a Microsoft sign-in code/)).toHaveLength(1);
    expect(screen.getAllByText('Never send anyone your sign-in code.')).toHaveLength(1);
    // The stronger warning stands alone.
    expect(screen.queryByText(/asks for a password or a code/)).toBeNull();
  });

  it('marks a friend who spread one site to many rooms, also when told later', async () => {
    setup(signedIn(), {
      friends_messages: () => [
        message(1, ALEX.id, 'free skins: https://skins.example/a'),
        message(2, ALEX.id, 'привет'),
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    await screen.findByText('free skins: https://skins.example/a');
    expect(screen.queryByText(/'s account may have been/)).toBeNull();
    await act(async () => {
      await emit('friends://suspect', { room: 'other-room', messages: [1] });
    });
    expect(screen.queryByText(/'s account may have been/)).toBeNull();
    await act(async () => {
      await emit('friends://suspect', { room: ROOM, messages: [1] });
    });
    expect(screen.getByText(/Alex's account may have been hacked/)).toBeVisible();
    expect(screen.getAllByText(/This link was sent to many friends/)).toHaveLength(1);
    // The plain link warning gives way to the stronger one.
    expect(screen.queryByText(/This message has a link/)).toBeNull();
  });

  it('asks before sending what looks like a code, and sends it when told', async () => {
    const { calls } = setup(signedIn(), {
      friends_send: (args) => message(3, ME.id, (args as { body: string }).body),
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const box = await screen.findByRole('textbox', { name: 'Write a message' });
    fireEvent.change(box, { target: { value: '482913' } });
    fireEvent.keyDown(box, { key: 'Enter' });
    expect(await screen.findByText(/It looks like you're sending a password/)).toBeVisible();
    expect(calls.some((c) => c.cmd === 'friends_send')).toBe(false);
    // Changing the draft puts the question away.
    fireEvent.change(box, { target: { value: '48291' } });
    expect(screen.queryByText(/It looks like you're sending/)).toBeNull();
    fireEvent.change(box, { target: { value: '482913' } });
    fireEvent.keyDown(box, { key: 'Enter' });
    fireEvent.click(await screen.findByRole('button', { name: 'Send anyway' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_send')?.args).toEqual({
        room: ROOM,
        body: '482913',
      });
    });
  });

  it('reports a reason from the list, in the moderators’ words', async () => {
    const { calls } = setup(signedIn(), { friends_report: () => null });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Report' }));
    // One list of reasons, not a button each; nothing goes before a choice.
    const reason = within(panel).getByRole('combobox', { name: 'Reason' });
    expect(reason).toHaveFocus();
    const send = within(panel).getByRole('button', { name: 'Report' });
    expect(send).toBeDisabled();
    expect(within(panel).queryByRole('button', { name: 'Account taken over' })).toBeNull();
    fireEvent.change(reason, { target: { value: 'hijacked' } });
    fireEvent.click(send);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_report')?.args).toEqual({
        message: 2,
        reason: 'Аккаунт взломан',
      });
    });
  });

  it('reports a screenshot with its picture, through the core’s screenshot report', async () => {
    const shot: ChatMessage = {
      ...message(2, ALEX.id, ''),
      kind: 'shot',
      body: JSON.stringify({ size: 10, sha256: 'a'.repeat(64), width: 10, height: 10 }),
    };
    const { calls } = setup(signedIn(), {
      friends_messages: () => [message(1, ME.id, 'hi'), shot],
      shot_fetch: () => 'waiting',
      shot_report: () => null,
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Report' }));
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Reason' }), {
      target: { value: 'scam' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Report' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'shot_report')?.args).toEqual({
        message: 2,
        reason: 'Мошенничество',
      });
    });
    expect(calls.some((c) => c.cmd === 'friends_report')).toBe(false);
  });

  it('says why a screenshot’s report did not go', async () => {
    const shot: ChatMessage = {
      ...message(2, ALEX.id, ''),
      kind: 'shot',
      body: JSON.stringify({ size: 10, sha256: 'a'.repeat(64), width: 10, height: 10 }),
    };
    setup(signedIn(), {
      friends_messages: () => [shot],
      shot_fetch: () => 'waiting',
      shot_report: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core refuses with the bare word
        throw 'network';
      },
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Report' }));
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Reason' }), {
      target: { value: 'hijacked' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Report' }));
    expect(
      await within(panel).findByText('Can’t reach your friend or the server. Try again later.'),
    ).toBeVisible();
    expect(within(panel).getByRole('combobox', { name: 'Reason' })).toBeVisible();
  });

  it('shows the safety tip until it is put away', async () => {
    window.localStorage.removeItem('friends.safety-tip');
    setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText(/Keep your account safe/)).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Got it' }));
    expect(within(panel).queryByText(/Keep your account safe/)).toBeNull();
    expect(window.localStorage.getItem('friends.safety-tip')).toBe('1');
  });

  it('sends with Enter, keeps Shift+Enter for a new line', async () => {
    const { calls } = setup(signedIn(), {
      friends_send: (args) => message(3, ME.id, (args as { body: string }).body),
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const box = await screen.findByRole('textbox', { name: 'Write a message' });
    fireEvent.change(box, { target: { value: '  line one\n${7*7}  ' } });
    fireEvent.keyDown(box, { key: 'Enter', shiftKey: true });
    expect(calls.some((c) => c.cmd === 'friends_send')).toBe(false);
    fireEvent.keyDown(box, { key: 'Enter' });
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_send')?.args).toEqual({
        room: ROOM,
        body: 'line one\n${7*7}',
      });
    });
    await waitFor(() => {
      expect(box).toHaveValue('');
    });
    expect(screen.getByText(/\$\{7\*7\}/)).toBeVisible();
  });

  it('adds a message that arrives while the chat is open', async () => {
    setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const history = await screen.findByRole('list', { name: 'Alex' });
    await waitFor(() => {
      expect(within(history).getByText('hi')).toBeVisible();
    });
    await act(async () => {
      await emit('friends://message', message(9, ALEX.id, 'are you there?'));
      // Another room's message stays out of this one.
      await emit('friends://message', { ...message(10, ALEX.id, 'elsewhere'), room: 'other' });
    });
    expect(within(history).getByText('are you there?')).toBeVisible();
    expect(within(history).queryByText('elsewhere')).toBeNull();
  });

  it('cannot write to someone who is no longer a friend', async () => {
    setup(signedIn({ friends: [{ ...NOTCH, at: 2, online: false, playing: null }] }));
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await screen.findByText(/no longer friends/)).toBeVisible();
    expect(screen.queryByRole('textbox', { name: 'Write a message' })).toBeNull();
  });

  it('asks by nick and says why a nick is refused', async () => {
    const { calls } = setup(signedIn(), {
      friends_request: (args) => {
        const nick = (args as { nick: string }).nick;
        if (nick === 'Alex') return 'friends';
        // The core rejects with the problem's name, a plain string.
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw 'no_such_nick';
      },
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const input = within(panel).getByRole('textbox', { name: 'Add a friend by nick' });
    fireEvent.change(input, { target: { value: "x' OR 1=1; --" } });
    fireEvent.click(within(panel).getByRole('button', { name: 'Send request' }));
    // No one has the nick: the invite says so and offers the player's own link.
    expect(await within(panel).findByText("No one on Fenek is called x' OR 1=1; --")).toBeVisible();
    expect(calls.find((c) => c.cmd === 'friends_request')?.args).toEqual({ nick: "x' OR 1=1; --" });
    fireEvent.change(input, { target: { value: ' Alex ' } });
    fireEvent.click(within(panel).getByRole('button', { name: 'Send request' }));
    expect(await within(panel).findByText('You and Alex are friends now.')).toBeVisible();
  });

  it('blocks only after confirming', async () => {
    const { calls } = setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const row = within(panel).getByText('Notch_1').closest('li') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: 'Actions for Notch_1' }));
    fireEvent.click(within(row).getByRole('menuitem', { name: 'Block' }));
    expect(calls.some((c) => c.cmd === 'friends_act')).toBe(false);
    const confirm = within(panel).getByRole('alertdialog');
    expect(confirm).toHaveTextContent('Block Notch_1? They won’t be told.');
    fireEvent.click(within(confirm).getByRole('button', { name: 'Block' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_act')?.args).toEqual({
        action: 'block',
        id: NOTCH.id,
      });
    });
  });

  it('reports a friend’s skin and says when there is none of ours', async () => {
    let answer: () => unknown = () => null;
    const { calls } = setup(signedIn(), { skins_report: () => answer() });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const row = within(panel).getByText('Notch_1').closest('li') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: 'Actions for Notch_1' }));
    fireEvent.click(within(row).getByRole('menuitem', { name: /^Report skin/ }));
    expect(
      await within(panel).findByText('Your report on Notch_1’s skin was sent. Thank you!'),
    ).toHaveAttribute('role', 'status');
    expect(calls.find((c) => c.cmd === 'skins_report')?.args).toEqual({
      kind: 'skin',
      nick: 'Notch_1',
    });

    answer = () => {
      // The core rejects with the problem's word, as Tauri does.
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      throw 'gone';
    };
    fireEvent.click(within(row).getByRole('button', { name: 'Actions for Notch_1' }));
    fireEvent.click(within(row).getByRole('menuitem', { name: /^Report skin/ }));
    expect(
      await within(panel).findByText('Notch_1 has no launcher skin to report.'),
    ).toHaveAttribute('role', 'alert');
    expect(within(panel).queryByText(/Your report on/)).toBeNull();
  });

  it('accepts, declines and cancels requests', async () => {
    const { calls } = setup(
      signedIn({
        incoming: [{ ...NOTCH, at: 3, online: false, playing: null }],
        outgoing: [{ id: 'x', nick: 'Herobrine', at: 4, online: false, playing: null }],
      }),
    );
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Requests/ }));
    fireEvent.click(within(panel).getByRole('button', { name: 'Accept' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_act')?.args).toEqual({
        action: 'accept',
        id: NOTCH.id,
      });
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'friends_act')[1]?.args).toEqual({
        action: 'cancel',
        id: 'x',
      });
    });
  });

  it('makes a group of at least two friends with a name', async () => {
    const { calls } = setup(signedIn(), {
      friends_create_group: () => '20000000-0000-4000-8000-000000000002',
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: 'New group' }));
    const create = within(panel).getByRole('button', { name: 'Create' });
    expect(create).toBeDisabled();
    fireEvent.change(within(panel).getByRole('textbox', { name: 'Group name' }), {
      target: { value: 'Builders' },
    });
    fireEvent.click(within(panel).getByRole('checkbox', { name: 'Alex' }));
    expect(create).toBeDisabled();
    fireEvent.click(within(panel).getByRole('checkbox', { name: 'Notch_1' }));
    fireEvent.click(create);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_create_group')?.args).toEqual({
        name: 'Builders',
        members: [ALEX.id, NOTCH.id],
      });
    });
  });

  it('leaves a group only after confirming', async () => {
    const group = direct({
      kind: 'group',
      name: 'Builders',
      owner: ALEX.id,
      members: [ME, ALEX, NOTCH],
    });
    const { calls } = setup(signedIn({ rooms: [group] }));
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Builders/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: /3 people/ }));
    // In the members, beside the friends with no chat yet in the list.
    expect(within(panel).getAllByText('Notch_1')).toHaveLength(2);
    const menu = within(panel).getByRole('button', { name: 'Chat actions' });
    fireEvent.click(menu);
    fireEvent.click(within(panel).getByRole('menuitem', { name: 'Leave group' }));
    const asked = within(panel).getByRole('alertdialog');
    expect(asked).toHaveFocus();
    fireEvent.click(within(asked).getByRole('button', { name: 'Cancel' }));
    expect(menu).toHaveFocus();
    expect(calls.some((c) => c.cmd === 'friends_change_room')).toBe(false);
    fireEvent.click(menu);
    fireEvent.click(within(panel).getByRole('menuitem', { name: 'Leave group' }));
    fireEvent.click(
      within(within(panel).getByRole('alertdialog')).getByRole('button', {
        name: 'Leave group',
      }),
    );
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_change_room')?.args).toEqual({
        room: ROOM,
        action: 'remove',
        value: ME.id,
      });
    });
  });

  it('shows who is online and what they play, and hides me when asked', async () => {
    const { calls } = setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const list = within(panel).getByRole('tabpanel');
    expect(within(list).getByText('Minecraft 1.21.1 · Fabric')).toBeVisible();
    expect(within(list).queryAllByText('Online')).toHaveLength(0);
    const show = within(panel).getByRole('checkbox', { name: 'Let friends see when I’m online' });
    expect(show).toBeChecked();
    fireEvent.click(show);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_set_visible')?.args).toEqual({
        visible: false,
      });
    });
  });

  it('says when a moderator muted me and offers no box to write in', async () => {
    setup(signedIn({ sanction: { kind: 'mute', until: 0 } }));
    const panel = await openPanel();
    expect(
      within(panel).getByText('A moderator has muted you. You can’t send messages.'),
    ).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    await screen.findByRole('list', { name: 'Alex' });
    expect(within(panel).queryByRole('textbox', { name: 'Write a message' })).toBeNull();
  });

  it('takes a message a moderator removed out of the open chat', async () => {
    setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const history = await screen.findByRole('list', { name: 'Alex' });
    await waitFor(() => {
      expect(within(history).getByText(HOSTILE)).toBeVisible();
    });
    await act(async () => {
      await emit('friends://removed', { room: ROOM, message: 2 });
    });
    await waitFor(() => {
      expect(within(history).queryByText(HOSTILE)).toBeNull();
    });
    expect(within(history).getByText('hi')).toBeVisible();
  });

  it('reads what came, changed and went while the connection was lost', async () => {
    let page = [
      message(1, ME.id, 'hi'),
      message(2, ALEX.id, 'soon gone'),
      message(3, ALEX.id, 'tpyo'),
    ];
    const { calls } = setup(signedIn({ unread: 0, rooms: [direct({ unread: 0 })] }), {
      friends_messages: () => page,
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText('soon gone')).toBeVisible();
    const asked = () => calls.filter((c) => c.cmd === 'friends_messages').length;
    expect(asked()).toBe(1);

    await act(async () => {
      await emit('friends://state', signedIn({ connected: false }));
    });
    expect(asked()).toBe(1);
    page = [
      message(1, ME.id, 'hi'),
      message(3, ALEX.id, 'typo'),
      message(4, ALEX.id, 'missed you'),
    ];
    await act(async () => {
      await emit('friends://state', signedIn());
    });
    expect(await within(panel).findByText('missed you')).toBeVisible();
    expect(asked()).toBe(2);
    expect(within(panel).queryByText('soon gone')).toBeNull();
    expect(within(panel).queryByText('tpyo')).toBeNull();
    expect(within(panel).getByText('typo')).toBeVisible();
  });

  it('leaves no hole when more than a page came while the connection was lost', async () => {
    const run = (from: number) =>
      Array.from({ length: 50 }, (_, i) => message(from + i, ALEX.id, `line ${String(from + i)}`));
    let page = run(1);
    setup(signedIn({ unread: 0, rooms: [direct({ unread: 0 })] }), {
      friends_messages: () => page,
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText('line 50')).toBeInTheDocument();
    await act(async () => {
      await emit('friends://state', signedIn({ connected: false }));
    });
    page = run(80);
    await act(async () => {
      await emit('friends://state', signedIn());
    });
    expect(await within(panel).findByText('line 129')).toBeInTheDocument();
    expect(within(panel).queryByText('line 50')).toBeNull();
    expect(within(panel).getByRole('button', { name: /[Ee]arlier/ })).toBeInTheDocument();
  });

  it('reports a request as spam or declines them all', async () => {
    const { calls } = setup(
      signedIn({
        incoming: [
          { ...NOTCH, at: 3, online: false, playing: null },
          { id: 'y', nick: 'buy_gold_cheap', at: 4, online: false, playing: null },
        ],
      }),
    );
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Requests/ }));
    const spam = within(panel).getAllByRole('button', { name: 'Spam' });
    fireEvent.click(spam[1] as HTMLElement);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_report_request')?.args).toEqual({ id: 'y' });
    });
    // While the report is on its way the other buttons take no press.
    const all = within(panel).getByRole('button', { name: 'Decline all' });
    await waitFor(() => {
      expect(all).not.toHaveAttribute('aria-disabled');
    });
    fireEvent.click(all);
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'friends_decline_all')).toBe(true);
    });
  });

  it('follows state the core sends', async () => {
    setup(signedOut);
    const panel = await openPanel();
    expect(within(panel).getByText(/need a free launcher account/)).toBeVisible();
    await act(async () => {
      await emit('friends://state', signedIn({ connected: false }));
    });
    expect(within(panel).getByText('Not connected. Trying again…')).toBeVisible();
    expect(within(panel).getByRole('tab', { name: /Chats/ })).toBeVisible();
  });

  it('says to confirm the email, not to sign in, and checks again', async () => {
    const { calls } = setup(
      { ...signedOut, signedIn: true, problem: 'email_not_confirmed' },
      { launcher_account_recheck: () => false },
    );
    const panel = await openPanel();
    expect(within(panel).getByText(/Friends and chats will open once/)).toBeVisible();
    expect(within(panel).queryByText(/need a free launcher account/)).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Check again' }));
    expect(await within(panel).findByText(/Not confirmed yet/)).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Send again' }));
    expect(await within(panel).findByText(/Email sent\. Check your spam/)).toBeVisible();
    expect(calls.map((c) => c.cmd)).toEqual(
      expect.arrayContaining(['launcher_account_recheck', 'launcher_account_resend_confirmation']),
    );
  });

  it('lets a report be closed without sending it', async () => {
    const { calls } = setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Report' }));
    fireEvent.click(within(panel).getByRole('button', { name: 'Cancel' }));
    expect(within(panel).queryByRole('combobox', { name: 'Reason' })).toBeNull();
    // Escape closes the report, and only the report.
    fireEvent.click(within(panel).getByRole('button', { name: 'Report' }));
    fireEvent.keyDown(within(panel).getByRole('combobox', { name: 'Reason' }), {
      key: 'Escape',
    });
    expect(within(panel).queryByRole('combobox', { name: 'Reason' })).toBeNull();
    expect(screen.getByRole('region', { name: 'Friends and chats' })).toBeVisible();
    expect(calls.some((c) => c.cmd === 'friends_report')).toBe(false);
  });

  it('keeps unread chats apart and marks where new messages begin', async () => {
    const OTHER = '10000000-0000-4000-8000-000000000002';
    setup(
      signedIn({
        rooms: [
          direct(),
          direct({
            id: OTHER,
            members: [ME, NOTCH],
            last: { ...message(1, NOTCH.id, 'old'), room: OTHER },
            unread: 0,
          }),
        ],
      }),
    );
    const panel = await openPanel();
    const unread = within(panel).getByRole('heading', { name: 'Unread' });
    const read = within(panel).getByRole('heading', { name: 'Read' });
    expect(unread.compareDocumentPosition(read) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const divider = await within(panel).findByRole('separator');
    expect(divider).toHaveTextContent('New messages');
    // Before Alex's message, after mine.
    expect(divider.nextElementSibling).toHaveTextContent('Alex');
    expect(divider.previousElementSibling).toHaveTextContent('hi');
  });

  it('shows that messages are loading', async () => {
    setup(signedIn(), { friends_messages: () => new Promise(() => undefined) });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText('Loading messages…')).toBeVisible();
  });

  it('turns the sound and system notifications off', async () => {
    const { calls } = setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Friends/ }));
    fireEvent.click(within(panel).getByRole('checkbox', { name: /Play a sound for new messages/ }));
    fireEvent.click(within(panel).getByRole('checkbox', { name: /Show system notifications/ }));
    await waitFor(() => {
      expect(
        calls
          .filter((c) => c.cmd === 'set_app_settings')
          .map((c) => (c.args as { request: { payload: unknown } }).request.payload),
      ).toEqual([{ chatSound: false }, { chatNotifications: false }]);
    });
  });

  it('invites a friend to the server the game is on', async () => {
    const instance = instanceFixture({ versionId: '1.21.1' });
    const playing = snapshotFixture({
      instances: [instance],
      currentRun: {
        runId: 'r1',
        kind: 'game',
        instanceId: instance.id,
        state: 'running',
        startedAt: '2026-10-19T12:00:00Z',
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
        server: 'play.example.com:25565',
      },
    });
    const { calls } = setup(
      signedIn(),
      {
        friends_send: (args) => ({
          ...message(9, ME.id, (args as { body: string }).body),
        }),
        friends_open_direct: () => ROOM,
      },
      playing,
    );
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Friends/ }));
    fireEvent.click(within(panel).getByRole('button', { name: 'Actions for Alex' }));
    fireEvent.click(
      within(panel).getByRole('menuitem', { name: 'Invite to play.example.com:25565' }),
    );
    expect(await within(panel).findByText('Invite sent to Alex.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'friends_send')?.args).toEqual({
      room: ROOM,
      body: '🎮 invite play.example.com:25565 1.21.1',
    });
  });

  it('shows an invite as a card and joins with an installation of that version', async () => {
    const old = instanceFixture({
      id: 'old',
      versionId: '1.20.4',
      displayName: 'Old',
      health: 'ready',
    });
    const match = instanceFixture({
      id: 'match',
      versionId: '1.21.1',
      displayName: 'Survival',
      health: 'ready',
    });
    const { calls } = setup(
      signedIn(),
      {
        friends_messages: () => [
          message(1, ALEX.id, '🎮 invite play.example.com:25565 1.21.1'),
          message(2, ALEX.id, '🎮 invite evil host; --demo 1.21.1'),
        ],
      },
      snapshotFixture({ instances: [old, match] }),
    );
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText('Alex invited you to a server')).toBeVisible();
    expect(within(panel).getByText('play.example.com:25565')).toBeVisible();
    // Not a valid invite: plain text, no button.
    expect(within(panel).getByText('🎮 invite evil host; --demo 1.21.1')).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Join' }));
    await waitFor(() => {
      const launch = calls.find((c) => c.cmd === 'launch_game')?.args as {
        request: { payload: unknown };
      };
      expect(launch.request.payload).toEqual({
        instanceId: 'match',
        server: 'play.example.com:25565',
      });
    });
  });

  it('says what is missing to join', async () => {
    setup(
      signedIn(),
      { friends_messages: () => [message(1, ALEX.id, '🎮 invite play.example.com:25565 1.7.10')] },
      snapshotFixture({ instances: [instanceFixture({ versionId: '1.21.1', health: 'ready' })] }),
    );
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(
      await within(panel).findByText(/You don’t have a Minecraft 1.7.10 installation/),
    ).toBeVisible();
    expect(within(panel).queryByRole('button', { name: 'Join' })).toBeNull();
  });

  it('shows what a world invite leads to, and joins the room only on a press', async () => {
    const code = 'AbCdEfGhIjKlMnOpQrStUv';
    const { calls, onOpenWorld } = setup(signedIn(), {
      friends_messages: () => [
        message(1, ALEX.id, `🌍 world ${code}`),
        message(2, ALEX.id, '🌍 world ../../v1/rooms'),
      ],
      worlds_preview: () => ({
        room: ROOM,
        name: 'Our base',
        ownerNick: 'Alex',
        members: 2,
        minecraft: '1.21.1',
        mods: 12,
        hosting: true,
      }),
      worlds_redeem: () => ({ id: ROOM, name: 'Our base' }),
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText('Alex invited you to a world')).toBeVisible();
    // Not a code: plain text, no card.
    expect(within(panel).getByText('🌍 world ../../v1/rooms')).toBeVisible();
    // The facts come by themselves; looking joins nothing.
    expect(await within(panel).findByText('Our base, Minecraft 1.21.1, 12 mods')).toBeVisible();
    expect(within(panel).getByText('Open now')).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'worlds_preview').map((c) => c.args)).toEqual([{ code }]);
    expect(calls.some((c) => c.cmd === 'worlds_redeem')).toBe(false);
    fireEvent.click(within(panel).getByRole('button', { name: 'Join room' }));
    await waitFor(() => {
      expect(onOpenWorld).toHaveBeenCalledWith(ROOM);
    });
    expect(calls.find((c) => c.cmd === 'worlds_redeem')?.args).toEqual({ code });
  });

  it('lets the one who sent a world invite open the room, and says when a code is spent', async () => {
    const mineCode = 'MineMineMineMineMine01';
    const spentCode = 'SpentSpentSpentSpent01';
    const { calls, onOpenWorld } = setup(signedIn(), {
      friends_messages: () => [
        message(1, ME.id, `🌍 world ${mineCode}`),
        message(2, ALEX.id, `🌍 world ${spentCode}`),
      ],
      worlds_preview: (args) => {
        if ((args as { code: string }).code === spentCode) {
          throw Object.assign(new Error('Our worlds server refused the request.'), {
            code: 'INVALID_INPUT',
            retryable: false,
            diagnosticId: 'd-1',
            safeDetails: { worldsProblem: 'invite_invalid' },
          });
        }
        return {
          room: ROOM,
          name: 'Our base',
          ownerNick: 'Steve_2',
          members: 1,
          minecraft: '1.21.1',
          mods: null,
          hosting: false,
        };
      },
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(await within(panel).findByText('Our base, Minecraft 1.21.1')).toBeVisible();
    expect(within(panel).queryByText('Open now')).toBeNull();
    // A refused code says so and offers nothing to press.
    expect(
      await within(panel).findByText('This invite code is wrong, already used or expired.'),
    ).toBeVisible();
    expect(within(panel).queryByRole('button', { name: 'Join room' })).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Open room' }));
    expect(onOpenWorld).toHaveBeenCalledWith(ROOM);
    expect(calls.some((c) => c.cmd === 'worlds_redeem')).toBe(false);
  });

  it('answers a request for a world invite with a code for the room of that name', async () => {
    forgetAsks();
    const code = 'ReplyReplyReplyReply01';
    const room = (id: string, name: string, role: string, hosting: boolean) => ({
      id,
      name,
      role,
      hosting,
    });
    const { calls } = setup(signedIn(), {
      friends_messages: () => [
        message(1, ALEX.id, '🙋 world Our base'),
        message(2, ME.id, '🙋 world Their place'),
        message(3, ALEX.id, '🙋 world \u202egnp.exe'),
      ],
      worlds_rooms: () => [
        room('20000000-0000-4000-8000-000000000001', 'Our base', 'member', true),
        room('20000000-0000-4000-8000-000000000002', 'Our base', 'manager', false),
        room('20000000-0000-4000-8000-000000000003', 'Elsewhere', 'owner', true),
      ],
      worlds_invite: () => ({
        invite: { id: 'i-1', created: 1, expires: 2, maxUses: 1, uses: 0 },
        code,
      }),
      friends_send: (args) => ({
        ...message(4, ME.id, (args as { body: string }).body),
        room: (args as { room: string }).room,
      }),
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(
      await within(panel).findByText('Alex is asking for an invite to “\u2068Our base\u2069”'),
    ).toBeVisible();
    // The one who asked sees the request alone; a name with a direction override is text.
    expect(
      within(panel).getByText('You asked for an invite to “\u2068Their place\u2069”'),
    ).toBeVisible();
    expect(within(panel).getByText('🙋 world \u202egnp.exe')).toBeVisible();
    // The room of that name this player manages, not the one they are only in.
    expect(
      await within(panel).findByText(
        'A one-time code to join “\u2068Our base\u2069”, valid for 24 hours',
      ),
    ).toBeVisible();
    press(within(panel).getByRole('button', { name: 'Send an invite' }));
    expect(await within(panel).findByText('Invite sent')).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'worlds_invite').map((c) => c.args)).toEqual([
      { room: '20000000-0000-4000-8000-000000000002', hours: 24, uses: 1 },
    ]);
    expect(calls.filter((c) => c.cmd === 'friends_send').map((c) => c.args)).toEqual([
      { room: ROOM, body: `🌍 world ${code}` },
    ]);
    // The invite shows in the chat at once.
    expect(await within(panel).findByText('World invite')).toBeVisible();
    expect(within(panel).queryByRole('button', { name: 'Send an invite' })).toBeNull();
  });

  it('says who can invite when no room of that name is managed here', async () => {
    forgetAsks();
    const { calls } = setup(signedIn(), {
      friends_messages: () => [message(1, ALEX.id, '🙋 world Our base')],
      worlds_rooms: () => [
        {
          id: '20000000-0000-4000-8000-000000000001',
          name: 'Our base',
          role: 'member',
          hosting: true,
        },
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    expect(
      await within(panel).findByText(
        "Only the world's owner or a manager can invite people to it.",
      ),
    ).toBeVisible();
    expect(within(panel).queryByRole('button', { name: 'Send an invite' })).toBeNull();
    expect(calls.some((c) => c.cmd === 'worlds_invite')).toBe(false);
  });

  it('says which world a friend plays in', async () => {
    setup(
      signedIn({
        friends: [{ ...ALEX, at: 1, online: true, playing: '🌍 Our base' }],
      }),
    );
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Friends/ }));
    expect(await within(panel).findByText('In Our base')).toBeVisible();
  });

  it('moves between tabs with the arrow keys, Home and End, and shows counts', async () => {
    setup(signedIn({ incoming: [{ ...NOTCH, at: 3, online: false, playing: null }] }));
    const panel = await openPanel();
    const chats = within(panel).getByRole('tab', { name: 'Chats (1)' });
    expect(chats).toHaveAttribute('aria-selected', 'true');
    expect(chats).toHaveAttribute('tabindex', '0');
    expect(within(panel).getByRole('tab', { name: 'Friends' })).toHaveAttribute('tabindex', '-1');
    fireEvent.keyDown(chats, { key: 'ArrowRight' });
    expect(within(panel).getByRole('tab', { name: 'Friends' })).toHaveFocus();
    expect(within(panel).getByRole('tabpanel')).toHaveAccessibleName('Friends');
    fireEvent.keyDown(within(panel).getByRole('tab', { name: 'Friends' }), { key: 'ArrowRight' });
    expect(within(panel).getByRole('tab', { name: 'Requests (1)' })).toHaveFocus();
    fireEvent.keyDown(within(panel).getByRole('tab', { name: 'Requests (1)' }), { key: 'End' });
    expect(within(panel).getByRole('tab', { name: 'Minecraft' })).toHaveFocus();
    fireEvent.keyDown(within(panel).getByRole('tab', { name: 'Minecraft' }), {
      key: 'ArrowRight',
    });
    expect(chats).toHaveFocus();
    // Right to left, the arrows follow the reading direction.
    within(panel).getByRole('tablist').style.direction = 'rtl';
    fireEvent.keyDown(chats, { key: 'ArrowRight' });
    expect(within(panel).getByRole('tab', { name: 'Minecraft' })).toHaveFocus();
    fireEvent.keyDown(within(panel).getByRole('tab', { name: 'Minecraft' }), { key: 'Home' });
    expect(chats).toHaveFocus();
  });

  it('offers a new group only with two friends or more, and says why', async () => {
    setup(signedIn({ friends: [{ ...ALEX, at: 1, online: true, playing: null }] }));
    const panel = await openPanel();
    const plus = within(panel).getByRole('button', { name: 'New group' });
    // Its own picture, people, so it does not read as a second Add a friend.
    expect(plus.querySelector('svg')?.innerHTML).toBe(iconPaths('users'));
    expect(plus).toHaveAttribute('aria-disabled', 'true');
    expect(plus).toHaveAttribute('title', 'A group needs at least two friends.');
    fireEvent.click(plus);
    expect(within(panel).queryByRole('textbox', { name: 'Group name' })).toBeNull();
    // A press says why, to everyone.
    expect(within(panel).getByText('A group needs at least two friends.')).toHaveAttribute(
      'role',
      'status',
    );
  });

  it('shows the chosen chat beside the list and keeps the place when opened again', async () => {
    const { calls } = setup(signedIn(), { friends_open_direct: () => ROOM });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: 'Help: Online now' }));
    expect(screen.getByRole('tooltip')).toHaveTextContent('Choose a chat to read it here.');
    // Nothing is opened, and so read, by itself.
    expect(calls.some((c) => c.cmd === 'friends_messages')).toBe(false);
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const row = within(panel).getByText('Alex').closest('li') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: 'Message' }));
    // Message goes to the chat, in the Chats tab.
    expect(await within(panel).findByRole('list', { name: 'Alex' })).toBeVisible();
    expect(within(panel).getByRole('tab', { name: 'Chats (1)' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(within(panel).getByRole('button', { name: /^Alex/ })).toHaveAttribute(
      'aria-current',
      'true',
    );
    fireEvent.click(within(panel).getByRole('button', { name: 'Close' }));
    const again = await openPanel();
    expect(within(again).getByRole('list', { name: 'Alex' })).toBeVisible();
  });

  it('says every refusal in its own words', async () => {
    let refusal: FriendsProblem = 'network';
    setup(signedIn(), {
      friends_request: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core's problem code, as IPC rejects
        throw refusal;
      },
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const input = within(panel).getByRole('textbox', { name: 'Add a friend by nick' });
    for (const problem of FRIENDS_PROBLEMS) {
      refusal = problem;
      fireEvent.change(input, { target: { value: 'Kira_7' } });
      fireEvent.click(within(panel).getByRole('button', { name: 'Send request' }));
      const words =
        problem === 'no_such_nick'
          ? strings.friends.bring.noneTitle({ nick: 'Kira_7' })
          : strings.friends.problems[problem];
      expect(await within(panel).findByText(words)).toBeVisible();
    }
  });

  const until = Math.floor(Date.now() / 1000) + 86_400;
  it.each([
    [{ kind: 'mute', until }, 'A moderator has muted you. You can’t send messages until'],
    [{ kind: 'ban', until }, 'A moderator has turned off friends and chats for you until'],
    [{ kind: 'ban', until: 0 }, 'A moderator has blocked you from friends and chats.'],
  ] as const)('says how long a moderator’s word holds: %o', async (sanction, start) => {
    setup(signedIn({ sanction }));
    const panel = await openPanel();
    await waitFor(() => {
      expect(panel).toHaveTextContent(start);
    });
  });

  it('mutes a chat for a time', async () => {
    setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Chat actions' }));
    fireEvent.click(within(panel).getByRole('menuitem', { name: 'Mute notifications' }));
    expect(within(panel).getByRole('button', { name: '8 hours' })).toBeVisible();
  });

  it('offers to unmute a muted chat', async () => {
    setup(signedIn({ rooms: [direct({ mutedUntil: -1 })] }));
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Chat actions' }));
    expect(
      within(panel).getByRole('menuitem', { name: strings.friends.actions.unmuteRoom }),
    ).toBeVisible();
  });

  it('answers, edits and deletes a message', async () => {
    const t = strings.friends.actions;
    setup(signedIn(), {
      friends_messages: () => [
        message(1, ME.id, 'See you at the castle'),
        { ...message(2, ALEX.id, 'On my way'), replyTo: 9, reply: null },
        {
          ...message(3, ME.id, 'Bring torches'),
          created: Math.floor(Date.now() / 1000),
          editedAt: Math.floor(Date.now() / 1000),
        },
      ],
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const list = await screen.findByRole('list', { name: 'Alex' });
    await within(list).findByText('On my way');
    const mine = within(list).getByText('Bring torches').closest('li') as HTMLElement;
    const theirs = within(list).getByText('On my way').closest('li') as HTMLElement;
    fireEvent.click(within(theirs).getByRole('button', { name: t.reply }));
    expect(within(panel).getByText(t.replyingTo({ nick: 'Alex' }))).toBeVisible();
    fireEvent.click(within(mine).getByRole('button', { name: t.edit }));
    expect(within(panel).getByText(t.editing)).toBeVisible();
    fireEvent.click(within(mine).getByRole('button', { name: t.delete }));
    expect(within(panel).getByText(t.confirmDelete)).toBeVisible();
  });

  it('lists who is blocked and lets them back', async () => {
    setup(signedIn({ blocked: [{ ...NOTCH, at: 1, online: false, playing: null }] }));
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    expect(within(panel).getByRole('button', { name: /Unblock/ })).toBeVisible();
    expect(within(panel).getByText(strings.friends.blocked)).toBeVisible();
  });

  it('closes only the chat menu with Escape, and blocks after a question', async () => {
    const { calls } = setup(signedIn());
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const menu = await within(panel).findByRole('button', { name: 'Chat actions' });
    fireEvent.click(menu);
    expect(within(panel).getByRole('menuitem', { name: 'Remove from friends' })).toBeVisible();
    fireEvent.keyDown(within(panel).getByRole('menuitem', { name: 'Block' }), { key: 'Escape' });
    expect(within(panel).queryByRole('menu')).toBeNull();
    expect(screen.getByRole('region', { name: 'Friends and chats' })).toBeVisible();
    expect(menu).toHaveFocus();
    fireEvent.click(menu);
    fireEvent.click(within(panel).getByRole('menuitem', { name: 'Block' }));
    const asked = within(panel).getByRole('alertdialog');
    expect(asked).toHaveTextContent('Block Alex? They won’t be told.');
    // Escape closes the question, and only the question.
    fireEvent.keyDown(asked, { key: 'Escape' });
    expect(within(panel).queryByRole('alertdialog')).toBeNull();
    expect(screen.getByRole('region', { name: 'Friends and chats' })).toBeVisible();
    expect(calls.some((c) => c.cmd === 'friends_act')).toBe(false);
    fireEvent.click(menu);
    fireEvent.click(within(panel).getByRole('menuitem', { name: 'Block' }));
    fireEvent.click(
      within(within(panel).getByRole('alertdialog')).getByRole('button', { name: 'Block' }),
    );
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_act')?.args).toEqual({
        action: 'block',
        id: ALEX.id,
      });
    });
  });

  it('previews the last message as text: whose it is in a group, mine, invites in words', async () => {
    const GROUP = '10000000-0000-4000-8000-000000000003';
    const OTHER = '10000000-0000-4000-8000-000000000004';
    setup(
      signedIn({
        rooms: [
          direct({ unread: 0, last: message(5, ME.id, 'see you') }),
          direct({
            id: OTHER,
            members: [ME, NOTCH],
            unread: 0,
            last: { ...message(6, NOTCH.id, '🌍 world AbCdEfGhIjKlMnOpQrStUv'), room: OTHER },
          }),
          direct({
            id: GROUP,
            kind: 'group',
            name: 'Builders',
            members: [ME, ALEX, NOTCH],
            unread: 0,
            last: { ...message(7, ALEX.id, HOSTILE), room: GROUP },
          }),
        ],
        unread: 0,
      }),
    );
    const panel = await openPanel();
    expect(within(panel).getByText('You: see you')).toBeVisible();
    expect(within(panel).getByText('World invite')).toBeVisible();
    const group = within(panel).getByText(`Alex: ${HOSTILE}`);
    expect(group).toHaveAttribute('dir', 'auto');
    expect(document.querySelector('script')).toBeNull();
  });

  it('asks for the faces of everyone shown once, and shows only PNG ones', async () => {
    const HEAD = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAI';
    // Players of their own: faces are kept between tests as between lists.
    const KIRA = { id: '00000000-0000-4000-8000-000000000007', nick: 'Kira_7' };
    const MAX = { id: '00000000-0000-4000-8000-000000000008', nick: 'Max_7' };
    const { calls } = setup(
      signedIn({
        me: { ...ME, nick: 'Steve_7' },
        friends: [
          { ...KIRA, at: 1, online: true, playing: null },
          { ...MAX, at: 2, online: false, playing: null },
        ],
        incoming: [{ ...MAX, at: 3, online: false, playing: null }],
        rooms: [direct({ members: [ME, KIRA], last: null, unread: 0 })],
        unread: 0,
      }),
      { skins_heads: () => ({ Kira_7: HEAD, Max_7: 'javascript:alert(1)' }) },
    );
    const panel = await openPanel();
    // Kira_7's face wherever Kira_7 shows; Max_7's is no PNG, so it is the default face.
    await waitFor(() => {
      expect(panel.querySelectorAll('img').length).toBeGreaterThan(0);
    });
    // Fenek's own picture aside.
    for (const img of panel.querySelectorAll('img'))
      if (img.getAttribute('src') !== FENEK_PICTURE) expect(img).toHaveAttribute('src', HEAD);
    expect(calls.filter((c) => c.cmd === 'skins_heads').map((c) => c.args)).toEqual([
      { nicks: ['Kira_7', 'Max_7', 'Steve_7'] },
    ]);
  });

  it('goes away when the focus or a press goes outside it, and Escape works from anywhere', async () => {
    setup(signedIn());
    const outside = document.createElement('button');
    outside.textContent = 'Play';
    document.body.append(outside);
    const sheet = () => screen.queryByRole('region', { name: 'Friends and chats' });
    try {
      const button = await screen.findByRole('button', { name: /Friends and chats/ });
      fireEvent.click(button);
      // Tab out of the sheet: nothing under it is reached with the sheet still over it.
      act(() => {
        outside.focus();
      });
      expect(sheet()).toBeNull();
      expect(outside).toHaveFocus();
      fireEvent.click(button);
      fireEvent.pointerDown(outside);
      expect(sheet()).toBeNull();
      // A lost focus keeps it, and Escape still closes it.
      fireEvent.click(button);
      act(() => {
        (document.activeElement as HTMLElement).blur();
      });
      expect(sheet()).not.toBeNull();
      fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(sheet()).toBeNull();
      expect(button).toHaveFocus();
      // A dialog over it keeps it: its keys and focus are the dialog's.
      fireEvent.click(button);
      const box = document.createElement('div');
      const inside = document.createElement('button');
      box.append(inside);
      document.body.append(box);
      const id = Symbol('dialog');
      addDialog({ id, holds: (node) => box.contains(node), refocus: () => undefined });
      act(() => {
        inside.focus();
      });
      fireEvent.pointerDown(inside);
      fireEvent.keyDown(inside, { key: 'Escape' });
      expect(sheet()).not.toBeNull();
      removeDialog(id);
      box.remove();
    } finally {
      outside.remove();
    }
  });

  it('does not take the player back to a group left while they moved on', async () => {
    const group = direct({
      kind: 'group',
      name: 'Builders',
      owner: ALEX.id,
      members: [ME, ALEX, NOTCH],
    });
    let finish = () => undefined as unknown;
    setup(signedIn({ rooms: [group] }), {
      friends_change_room: () =>
        new Promise((done) => {
          finish = () => {
            done(null);
          };
        }),
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Builders/ }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Chat actions' }));
    fireEvent.click(within(panel).getByRole('menuitem', { name: 'Leave group' }));
    const asked = within(panel).getByRole('alertdialog');
    fireEvent.click(within(asked).getByRole('button', { name: 'Leave group' }));
    // While the answer goes, the question stays.
    const cancel = within(asked).getByRole('button', { name: 'Cancel' });
    await waitFor(() => {
      expect(cancel).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(cancel);
    fireEvent.keyDown(asked, { key: 'Escape' });
    expect(within(panel).getByRole('alertdialog')).toBe(asked);
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    await act(async () => {
      finish();
      await Promise.resolve();
    });
    expect(within(panel).getByRole('tab', { name: 'Friends' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('chimes for the chat on screen while a new group takes its place', async () => {
    vi.mocked(playChime).mockClear();
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    try {
      setup(signedIn());
      const panel = await openPanel();
      fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
      await within(panel).findByRole('list', { name: 'Alex' });
      await act(async () => {
        await emit('friends://message', message(9, ALEX.id, 'on screen'));
      });
      expect(playChime).not.toHaveBeenCalled();
      fireEvent.click(within(panel).getByRole('button', { name: 'New group' }));
      await act(async () => {
        await emit('friends://message', message(10, ALEX.id, 'behind the form'));
      });
      expect(playChime).toHaveBeenCalledTimes(1);
    } finally {
      hasFocus.mockRestore();
    }
  });

  it('keeps the focus in the sheet when what had it goes away', async () => {
    const group = direct({
      kind: 'group',
      name: 'Builders',
      owner: ME.id,
      members: [ME, ALEX, NOTCH],
    });
    let view = signedIn({
      rooms: [group, { ...direct(), id: '10000000-0000-4000-8000-000000000009' }],
    });
    setup(view, {
      friends_state: () => view,
      friends_create_group: () => ROOM,
    });
    const panel = await openPanel();
    // The new group's form: Cancel gives the focus back to "+", Create to the new chat.
    const plus = within(panel).getByRole('button', { name: 'New group' });
    fireEvent.click(plus);
    fireEvent.click(within(panel).getByRole('button', { name: 'Cancel' }));
    expect(plus).toHaveFocus();
    fireEvent.click(plus);
    fireEvent.change(within(panel).getByRole('textbox', { name: 'Group name' }), {
      target: { value: 'Builders' },
    });
    fireEvent.click(within(panel).getByRole('checkbox', { name: 'Alex' }));
    fireEvent.click(within(panel).getByRole('checkbox', { name: 'Notch_1' }));
    fireEvent.click(within(panel).getByRole('button', { name: 'Create' }));
    await waitFor(() => {
      expect(within(panel).getByRole('textbox', { name: 'Write a message' })).toHaveFocus();
    });
    // Renaming: Escape gives the focus back to Rename.
    fireEvent.click(within(panel).getByRole('button', { name: /3 people/ }));
    press(within(panel).getByRole('button', { name: 'Rename' }));
    expect(within(panel).getByRole('textbox', { name: 'Group name' })).toHaveFocus();
    fireEvent.keyDown(within(panel).getByRole('textbox', { name: 'Group name' }), {
      key: 'Escape',
    });
    expect(within(panel).getByRole('button', { name: 'Rename' })).toHaveFocus();
    // A member removed: the next one's button takes the focus.
    const alex = within(panel).getAllByText('Alex').at(-1)?.closest('li') as HTMLElement;
    within(alex).getByRole('button', { name: 'Remove from group' }).focus();
    view = signedIn({ rooms: [{ ...group, members: [ME, NOTCH] }] });
    await act(async () => {
      await emit('friends://state', view);
    });
    const notch = within(panel).getAllByText('Notch_1').at(-1)?.closest('li') as HTMLElement;
    expect(within(notch).getByRole('button', { name: 'Remove from group' })).toHaveFocus();
    // The chat itself gone: the open tab takes the focus.
    view = signedIn({ rooms: [], unread: 0 });
    await act(async () => {
      await emit('friends://state', view);
    });
    expect(within(panel).getByRole('tab', { name: 'Chats' })).toHaveFocus();
    // The friends are still there, each a press from a new chat.
    expect(within(panel).getByRole('heading', { name: 'No chat yet' })).toBeVisible();
  });

  it('gives the focus to the next friend when one is removed, and back from a report', async () => {
    let view = signedIn({
      friends: [
        { ...ALEX, at: 1, online: true, playing: null },
        { ...NOTCH, at: 2, online: false, playing: null },
      ],
    });
    setup(view, { friends_state: () => view, friends_report: () => null });
    const panel = await openPanel();
    // A report sent or dropped: the focus goes back to the message.
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const report = await within(panel).findByRole('button', { name: 'Report' });
    fireEvent.click(report);
    fireEvent.click(within(panel).getByRole('button', { name: 'Cancel' }));
    expect(within(panel).getByRole('button', { name: 'Report' })).toHaveFocus();
    fireEvent.click(within(panel).getByRole('button', { name: 'Report' }));
    // «Something else» opens a line for the player's own words.
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Reason' }), {
      target: { value: 'other' },
    });
    const words = within(panel).getByRole('textbox', { name: 'What’s wrong with it?' });
    expect(words).toHaveFocus();
    fireEvent.change(words, { target: { value: 'spam' } });
    fireEvent.submit(words);
    await waitFor(() => {
      expect(within(panel).getByText('Report sent. Thank you.')).toHaveFocus();
    });
    fireEvent.click(within(panel).getByRole('tab', { name: /Friends/ }));
    const row = within(panel).getByText('Alex').closest('li') as HTMLElement;
    press(within(row).getByRole('button', { name: 'Actions for Alex' }));
    fireEvent.click(within(row).getByRole('menuitem', { name: 'Remove from friends' }));
    press(within(within(row).getByRole('alertdialog')).getByRole('button', { name: 'Remove' }));
    view = signedIn({ friends: [{ ...NOTCH, at: 2, online: false, playing: null }] });
    await act(async () => {
      await emit('friends://state', view);
    });
    const next = within(panel).getByText('Notch_1').closest('li') as HTMLElement;
    expect(within(next).getByRole('button', { name: 'Message' })).toHaveFocus();
  });

  it('keeps "Earlier messages" while they come, then gives the focus to the list', async () => {
    const page = Array.from({ length: 50 }, (_, i) =>
      message(100 + i, ALEX.id, `line ${String(i)}`),
    );
    let finish = () => undefined as unknown;
    let pages = 0;
    setup(signedIn(), {
      friends_messages: () => {
        pages++;
        if (pages === 1) return page;
        return new Promise((done) => {
          finish = () => {
            done([message(1, ALEX.id, 'the first')]);
          };
        });
      },
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    const earlier = await within(panel).findByRole('button', { name: 'Earlier messages' });
    earlier.focus();
    fireEvent.click(earlier);
    const waiting = within(panel).getByRole('button', { name: 'Loading messages…' });
    expect(waiting).toBe(earlier);
    expect(waiting).toHaveAttribute('aria-disabled', 'true');
    expect(waiting).toHaveFocus();
    await act(async () => {
      finish();
      await Promise.resolve();
    });
    expect(await within(panel).findByText('the first')).toBeVisible();
    expect(within(panel).getByRole('list', { name: 'Alex' })).toHaveFocus();
  });

  it('shows a chat whose time no date can hold', async () => {
    setup(
      signedIn({ rooms: [direct({ last: { ...message(2, ALEX.id, 'when?'), created: 1e300 } })] }),
    );
    const panel = await openPanel();
    expect(within(panel).getByRole('button', { name: /when\?/ })).toBeVisible();
    expect(panel.querySelector('time')).not.toHaveAttribute('datetime');
  });

  it('stays under a launcher dialog, its scrim and the command palette', async () => {
    setup(signedIn());
    const sheet = () => screen.queryByRole('region', { name: 'Friends and chats' });
    const button = await screen.findByRole('button', { name: /Friends and chats/ });
    fireEvent.click(button);
    // A question of the launcher opens over it: a press on its scrim keeps the sheet.
    const question = render(
      <Dialog title="Start anyway?" onClose={() => undefined}>
        <button type="button">Start</button>
      </Dialog>,
    );
    const dialog = screen.getByRole('dialog', { name: 'Start anyway?' });
    fireEvent.pointerDown(dialog.parentElement as HTMLElement);
    fireEvent.pointerDown(within(dialog).getByRole('button', { name: 'Start' }));
    expect(sheet()).not.toBeNull();
    question.unmount();
    // A modal of its own (the command palette) takes the focus: the sheet waits under it.
    const palette = document.createElement('div');
    palette.setAttribute('aria-modal', 'true');
    const search = document.createElement('input');
    palette.append(search);
    document.body.append(palette);
    try {
      act(() => {
        search.focus();
      });
      fireEvent.keyDown(search, { key: 'Escape' });
      expect(sheet()).not.toBeNull();
    } finally {
      palette.remove();
    }
  });

  it('leaves the focus alone after a press on text, whatever changes in the lists', async () => {
    const request = (person: typeof ALEX, at: number) => ({
      ...person,
      at,
      online: false,
      playing: null,
    });
    const view = signedIn({ incoming: [request(ALEX, 3), request(NOTCH, 4)] });
    setup(view, { friends_state: () => view });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Requests/ }));
    const second = within(panel).getByText('Notch_1').closest('li') as HTMLElement;
    within(second).getByRole('button', { name: 'Spam' }).focus();
    // A press on the nick: the focus goes to nothing, and the row stays.
    await act(async () => {
      (document.activeElement as HTMLElement).blur();
      await Promise.resolve();
    });
    await act(async () => {
      await emit('friends://state', signedIn({ incoming: [request(ALEX, 3), request(NOTCH, 4)] }));
    });
    expect(document.body).toHaveFocus();
  });

  it('gives the focus back to the nick field only if it is still where the press left it', async () => {
    let answer: (result: string) => void = () => undefined;
    setup(signedIn(), {
      friends_request: () =>
        new Promise((done) => {
          answer = done;
        }),
    });
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: /Friends/ }));
    const field = within(panel).getByRole('textbox', { name: /Add a friend by nick/ });
    fireEvent.change(field, { target: { value: 'Kira_7' } });
    press(within(panel).getByRole('button', { name: 'Send request' }));
    // The player moves on while the request goes.
    const sound = within(panel).getByRole('checkbox', { name: /sound for new messages/ });
    sound.focus();
    await act(async () => {
      answer('sent');
      await Promise.resolve();
    });
    expect(await within(panel).findByText(/Kira_7/)).toBeVisible();
    expect(sound).toHaveFocus();
  });

  it('keeps the first unread message in sight while a card grows under it', async () => {
    const code = 'GrowGrowGrowGrowGrow01';
    let answer: (preview: unknown) => void = () => undefined;
    let page: (messages: ChatMessage[]) => void = () => undefined;
    setup(signedIn(), {
      friends_messages: () =>
        new Promise((done) => {
          page = done;
        }),
      worlds_preview: () =>
        new Promise((done) => {
          answer = done;
        }),
    });
    const offsetTop = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetTop');
    Object.defineProperty(HTMLElement.prototype, 'offsetTop', {
      configurable: true,
      get(this: HTMLElement) {
        return this.getAttribute('role') === 'separator' ? 480 : 0;
      },
    });
    try {
      const panel = await openPanel();
      fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
      const list = await within(panel).findByRole('list', { name: 'Alex' });
      // A list 300 px high with 800 px of messages; what the code sets is kept.
      const set: number[] = [];
      let top = 0;
      Object.defineProperties(list, {
        scrollHeight: { configurable: true, get: () => 800 },
        clientHeight: { configurable: true, get: () => 300 },
        scrollTop: {
          configurable: true,
          get: () => top,
          set: (value: number) => {
            top = Math.min(value, 500);
            set.push(value);
          },
        },
      });
      await act(async () => {
        page([message(1, ME.id, 'hi'), message(2, ALEX.id, `🌍 world ${code}`)]);
        await Promise.resolve();
      });
      expect(await within(panel).findByText('Alex invited you to a world')).toBeVisible();
      expect(set.length).toBeGreaterThan(0);
      expect(set.every((value) => value === 472)).toBe(true);
      const before = set.length;
      await act(async () => {
        answer({
          room: ROOM,
          name: 'Our base',
          ownerNick: 'Alex',
          members: 2,
          minecraft: '1.21.1',
          mods: null,
          hosting: false,
        });
        await Promise.resolve();
      });
      expect(await within(panel).findByText('Our base, Minecraft 1.21.1')).toBeVisible();
      await waitFor(() => {
        expect(set.length).toBeGreaterThan(before);
      });
      // The facts came in under it: the first unread message stays where it was put.
      expect(set.every((value) => value === 472)).toBe(true);
    } finally {
      if (offsetTop !== undefined)
        Object.defineProperty(HTMLElement.prototype, 'offsetTop', offsetTop);
    }
  });

  it('starts a player with no friends on three steps, and Add a friend finds the field', async () => {
    const { calls, onOpenWorlds } = setup(signedIn({ friends: [], rooms: [], unread: 0 }), {
      friends_request: () => 'sent',
    });
    const panel = await openPanel();
    expect(within(panel).getByRole('heading', { name: 'Add your first friend' })).toBeVisible();
    expect(within(panel).getByText('Your chats with friends will appear here.')).toBeVisible();
    const add = within(panel).getByRole('button', { name: 'Add a friend' });
    press(add);
    const field = within(panel).getByRole('textbox', { name: 'Add a friend by nick' });
    expect(field).toHaveFocus();
    fireEvent.change(field, { target: { value: 'Herobrine' } });
    fireEvent.click(within(panel).getByRole('button', { name: 'Send request' }));
    expect(await within(panel).findByText('Request sent to Herobrine.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'friends_request')?.args).toEqual({ nick: 'Herobrine' });
    // Pressed once, the field does not take the focus again on its own.
    fireEvent.click(within(panel).getByRole('tab', { name: 'Requests' }));
    expect(within(panel).getByRole('textbox', { name: 'Add a friend by nick' })).not.toHaveFocus();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Chats' }));
    fireEvent.click(within(panel).getByRole('button', { name: 'Open Worlds' }));
    expect(onOpenWorlds).toHaveBeenCalled();
  });

  it('opens the Friends tab on its field from the head when there are friends', async () => {
    setup(signedIn());
    const panel = await openPanel();
    press(within(panel).getByRole('button', { name: 'Add a friend' }));
    expect(within(panel).getByRole('tab', { name: 'Friends' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(within(panel).getByRole('textbox', { name: 'Add a friend by nick' })).toHaveFocus();
  });

  it('shows who is online beside the chats, asks for an invite and answers a request', async () => {
    // No rooms of the player's from an earlier test: Our base is someone else's world.
    forgetAsks();
    const { calls } = setup(
      signedIn({
        friends: [
          { ...ALEX, at: 1, online: true, playing: '🌍 Our base' },
          { ...NOTCH, at: 2, online: false, playing: null },
        ],
        incoming: [{ id: 'x', nick: 'Herobrine', at: 4, online: false, playing: null }],
      }),
      {
        friends_open_direct: () => ROOM,
        friends_send: (args) => message(9, ME.id, (args as { body: string }).body),
        worlds_rooms: () => [],
      },
    );
    const panel = await openPanel();
    const online = within(panel).getByRole('heading', { name: 'Online now' });
    expect(online).toBeVisible();
    expect(within(panel).getByText('In Our base', { selector: 'span' })).toBeVisible();
    fireEvent.click(
      await within(panel).findByRole('button', { name: /^Ask Alex for an invite to .Our base.$/ }),
    );
    expect(await within(panel).findByText('Request sent')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'friends_send')?.args).toEqual({
      room: ROOM,
      body: '🙋 world Our base',
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Accept: Herobrine' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'friends_act')?.args).toEqual({
        action: 'accept',
        id: 'x',
      });
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Open the request' }));
    expect(within(panel).getByRole('tab', { name: /Requests/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('opens a known chat at once, and shows what it said while it asks anew', async () => {
    const first = setup(signedIn());
    let panel = await openPanel();
    fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
    const row = within(panel).getByText('Alex').closest('li') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: 'Message' }));
    let history = await within(panel).findByRole('list', { name: 'Alex' });
    // The chat of two is in the view: no call to the service before it opens.
    expect(first.calls.some((c) => c.cmd === 'friends_open_direct')).toBe(false);
    await waitFor(() => {
      expect(within(history).getByText(HOSTILE)).toBeVisible();
    });

    // The launcher comes back to the chat; a moderator removed a message meanwhile.
    cleanup();
    let answer: (page: ChatMessage[]) => void = () => undefined;
    setup(signedIn(), {
      friends_messages: () =>
        new Promise<ChatMessage[]>((resolve) => {
          answer = resolve;
        }),
    });
    panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: /^Alex/ }));
    history = await within(panel).findByRole('list', { name: 'Alex' });
    expect(within(history).getByText('hi')).toBeVisible();
    expect(within(history).getByText(HOSTILE)).toBeVisible();
    expect(within(panel).queryByText('Loading messages…')).toBeNull();
    await act(async () => {
      answer([message(1, ME.id, 'hi')]);
      await Promise.resolve();
    });
    await waitFor(() => {
      expect(within(history).queryByText(HOSTILE)).toBeNull();
    });
    expect(within(history).getByText('hi')).toBeVisible();
  });

  it('opens a chat from a face online and from a friend with no chat yet', async () => {
    const { calls } = setup(signedIn({ rooms: [], unread: 0 }), {
      friends_open_direct: (args) => {
        // The room only comes once asked for.
        return (args as { id: string }).id === ALEX.id ? ROOM : 'other';
      },
    });
    const panel = await openPanel();
    const faces = within(panel).getByRole('list', { name: 'Online · 1' });
    fireEvent.click(within(faces).getByRole('button', { name: 'Message Alex' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'friends_open_direct')).toHaveLength(1);
    });
    const quiet = within(panel).getByRole('heading', { name: 'No chat yet' }).closest('section');
    fireEvent.click(within(quiet as HTMLElement).getByRole('button', { name: 'Message Notch_1' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'friends_open_direct').at(-1)?.args).toEqual({
        id: NOTCH.id,
      });
    });
  });

  it('finds chats and friends by name, and says when no one matches', async () => {
    setup(signedIn());
    const panel = await openPanel();
    const search = within(panel).getByRole('searchbox', { name: 'Search friends and chats' });
    fireEvent.change(search, { target: { value: 'NOTCH' } });
    expect(within(panel).queryByRole('button', { name: /^Alex/ })).toBeNull();
    expect(within(panel).getByRole('button', { name: 'Message Notch_1' })).toBeVisible();
    fireEvent.change(search, { target: { value: "<b>' OR 1=1" } });
    expect(within(panel).getByText('No one found.')).toBeVisible();
    fireEvent.change(search, { target: { value: '' } });
    expect(within(panel).getByRole('button', { name: /^Alex/ })).toBeVisible();
  });

  it('copies my nick to give it to a friend', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    try {
      setup(signedIn());
      const panel = await openPanel();
      // Beside the chats the nick takes the room and Copy is its icon alone.
      const copy = within(panel).getByRole('button', { name: 'Copy your nick' });
      expect(copy.textContent).toBe('');
      fireEvent.click(copy);
      expect(writeText).toHaveBeenCalledWith('Steve_2');
      await waitFor(() => {
        expect(copy).toHaveAttribute('data-copied');
      });
      expect(copy).toHaveAttribute('title', 'Copied');
      expect(within(panel).getByText('Copied')).toHaveAttribute('role', 'status');
    } finally {
      Reflect.deleteProperty(navigator, 'clipboard');
    }
  });

  describe('with Minecraft’s own friends', () => {
    const mcId = (n: number) => n.toString(16).padStart(32, '0');
    const mc: McFriendsView = {
      shown: 'ready',
      problem: null,
      account: { id: mcId(99), name: 'Steve_Mc' },
      accounts: [{ id: mcId(99), name: 'Steve_Mc' }],
      friends: [{ id: mcId(1), name: 'Lyosha_K', status: 'online', since: null }],
      incoming: [
        { id: mcId(7), name: 'Kostya_PvP' },
        { id: mcId(8), name: 'arina_mc' },
      ],
      outgoing: [],
      prefs: { friends: true, acceptInvites: true },
      updated: 1_800_000_000,
    };

    it('shows the list without a launcher account, under a word on signing in', async () => {
      forgetMcFriendsView();
      const { onOpenAccounts, calls } = setup(signedOut, { mc_friends_state: () => mc });
      const button = await screen.findByRole('button', { name: /2 friend requests/ });
      expect(within(button).getByText('2')).toBeVisible();
      // The badge is what the core has: nothing is asked of the service for it.
      expect(calls.some((c) => c.cmd === 'mc_friends_open')).toBe(false);
      const panel = await openPanel();
      expect(await within(panel).findByText('Lyosha_K')).toBeVisible();
      expect(within(panel).queryByRole('tablist')).toBeNull();
      expect(within(panel).getByText(/chat and play in worlds with friends/)).toBeVisible();
      fireEvent.click(within(panel).getByRole('button', { name: 'Sign in' }));
      expect(onOpenAccounts).toHaveBeenCalled();
    });

    it('gives way to the sign-in for Fenek', async () => {
      forgetMcFriendsView();
      setup(signedOut, { mc_friends_state: () => mc });
      await screen.findByRole('button', { name: /2 friend requests/ });
      act(() => {
        showChat(FENEK);
      });
      expect(screen.getByRole('heading', { name: 'Sign in to ask Fenek' })).toBeVisible();
      expect(screen.queryByText('Lyosha_K')).toBeNull();
    });

    it('keeps the old word for a signed-out player with no Microsoft account', async () => {
      forgetMcFriendsView();
      setup(signedOut, {
        mc_friends_state: () => ({ ...mc, shown: 'noAccount', account: null, accounts: [] }),
      });
      const panel = await openPanel();
      expect(await within(panel).findByText(/need a free launcher account/)).toBeVisible();
    });

    it('opens the Minecraft tab from its notification', async () => {
      forgetMcFriendsView();
      const clicks: unknown[] = [{ kind: 'minecraft' }];
      setup(signedIn(), {
        notification_clicked: () => clicks.shift() ?? null,
        mc_friends_state: () => mc,
      });
      const panel = await screen.findByRole('region', { name: 'Friends and chats' });
      expect(await within(panel).findByRole('tab', { name: /Minecraft/ })).toHaveAttribute(
        'aria-selected',
        'true',
      );
      expect(await within(panel).findByText('Kostya_PvP')).toBeVisible();
    });
  });

  describe('reactions and Fenek stickers', () => {
    it('sends a Fenek sticker, double-clicks to heart, and renders live reaction events', async () => {
      const { calls } = setup(signedIn(), {
        friends_messages: () => [
          {
            ...message(1, ALEX.id, 'Ready to mine?'),
            reactions: [{ emoji: '🔥', users: [ALEX.id] }],
          },
          { ...message(2, ME.id, 'fenek_hi'), kind: 'emote' },
        ],
        friends_send_emote: (args) => {
          const { emote } = args as { room: string; emote: string };
          return { ...message(3, ME.id, emote), kind: 'emote' };
        },
        friends_react: () => ({ added: true, replaced: null }),
      });

      await screen.findByRole('button', { name: /Friends and chats/ });
      act(() => {
        showChat(ROOM);
      });
      const panel = await screen.findByRole('region', { name: 'Friends and chats' });
      const msgText = await within(panel).findByText('Ready to mine?');
      expect(msgText).toBeVisible();

      // Existing Fenek sticker renders its bundled WebP image.
      const stickerImg = panel.querySelector('img[src="/emotes/fenek_hi.webp"]');
      expect(stickerImg).not.toBeNull();

      // Double-click message toggles quick heart ❤️.
      fireEvent.doubleClick(msgText);
      await waitFor(() => {
        expect(
          calls.some(
            (c) =>
              c.cmd === 'friends_react' &&
              (c.args as { message: number; emoji: string }).message === 1 &&
              (c.args as { message: number; emoji: string }).emoji === '❤️',
          ),
        ).toBe(true);
      });

      // Live WebSocket reaction event from Alex adds a diamond reaction chip.
      await act(async () => {
        await emit('friends://reaction', {
          room: ROOM,
          message: 1,
          account: ALEX.id,
          emoji: '💎',
          added: true,
        });
      });
      expect(await within(panel).findByRole('button', { name: /💎/ })).toBeVisible();

      // Open Emoji and stickers picker and send a Fenek sticker.
      fireEvent.click(within(panel).getByRole('button', { name: 'Emoji and stickers' }));
      const stickerBtn = await within(panel).findByRole('button', { name: 'fenek hi' });
      fireEvent.click(stickerBtn);
      await waitFor(() => {
        expect(
          calls.some(
            (c) =>
              c.cmd === 'friends_send_emote' &&
              (c.args as { room: string; emote: string }).emote === 'fenek_hi',
          ),
        ).toBe(true);
      });
    });
    it('drops the reaction the service replaced when a fourth one is added', async () => {
      const { calls } = setup(signedIn(), {
        friends_messages: () => [
          {
            ...message(1, ALEX.id, 'Ready to mine?'),
            reactions: [
              { emoji: '🔥', users: [ME.id] },
              { emoji: '💎', users: [ME.id, ALEX.id] },
              { emoji: '😂', users: [ME.id] },
            ],
          },
        ],
        friends_react: () => ({ added: true, replaced: '🔥' }),
      });

      await screen.findByRole('button', { name: /Friends and chats/ });
      act(() => {
        showChat(ROOM);
      });
      const panel = await screen.findByRole('region', { name: 'Friends and chats' });
      const msgText = await within(panel).findByText('Ready to mine?');
      expect(await within(panel).findByRole('button', { name: /^🔥 \(/ })).toBeVisible();

      fireEvent.doubleClick(msgText);
      await waitFor(() => {
        expect(calls.some((c) => c.cmd === 'friends_react')).toBe(true);
      });
      expect(await within(panel).findByRole('button', { name: /^❤️ \(/ })).toBeVisible();
      await waitFor(() => {
        expect(within(panel).queryByRole('button', { name: /^🔥 \(/ })).toBeNull();
      });
      expect(within(panel).getByRole('button', { name: /^💎 \(/ })).toBeVisible();
      expect(within(panel).queryByRole('alert')).toBeNull();
    });
  });

  describe('rich presence and DND status', () => {
    it('switches status from the header menu, joins a friend server in one click, and toggles server sharing', async () => {
      const serverFriend = {
        ...ALEX,
        at: 1000,
        online: true,
        status: 'online' as const,
        playing: 'Minecraft 1.21.1 · Fabric',
        activity: {
          kind: 'server' as const,
          version: '1.21.1',
          loader: 'fabric' as const,
          server: 'play.hypixel.net',
        },
      };
      const inst = instanceFixture({
        id: 'inst-fabric-1211',
        displayName: 'Fabric 1.21.1',
        versionId: '1.21.1',
        health: 'ready',
        loader: { kind: 'fabric', version: '0.16.10' },
      });
      const { calls } = setup(
        signedIn({ friends: [serverFriend], status: 'online' }),
        {},
        snapshotFixture({ instances: [inst] }),
      );
      const panel = await openPanel();

      // Switch status to Do not disturb from the header status pill menu.
      fireEvent.click(within(panel).getByRole('button', { name: /Status: Online/ }));
      fireEvent.click(within(panel).getByRole('menuitem', { name: /Do not disturb/ }));
      await waitFor(() => {
        expect(calls.find((c) => c.cmd === 'friends_set_status')?.args).toEqual({ status: 'dnd' });
      });

      // One-click Join friend's public server launches the matching installation with server address.
      fireEvent.click(within(panel).getByRole('button', { name: 'Join play.hypixel.net' }));
      await waitFor(() => {
        const launch = calls.find((c) => c.cmd === 'launch_game');
        expect(launch?.args).toMatchObject({
          request: {
            payload: {
              instanceId: 'inst-fabric-1211',
              server: 'play.hypixel.net',
            },
          },
        });
      });

      // Opt-in server sharing toggle in Friends tab defaults to OFF and patches friendsShareServer.
      fireEvent.click(within(panel).getByRole('tab', { name: 'Friends' }));
      const shareBox = within(panel).getByRole('checkbox', {
        name: 'Show the server I’m playing on to friends',
      });
      expect(shareBox).not.toBeChecked();
      fireEvent.click(shareBox);
      await waitFor(() => {
        const patch = calls.find((c) => c.cmd === 'set_app_settings')?.args as
          { request?: { payload?: { friendsShareServer?: boolean } } } | undefined;
        expect(patch?.request?.payload?.friendsShareServer).toBe(true);
      });
    });
  });
});
