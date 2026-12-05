import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FenekAnswer, FriendsView } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { FriendsCorner } from './FriendsCorner';
import {
  askFenek,
  earlierTurns,
  handed,
  loadConversation,
  reportable,
  takeHanded,
} from './fenekStore';

const ME = { id: '00000000-0000-4000-8000-000000000001', nick: 'Steve_2' };
const MARK = '0123456789abcdef0123456789abcdef';
const KEY = `fenek.chat.${ME.id}`;
const HOSTILE = '<img src=x onerror="alert(1)"><script>alert(2)</script>';

function view(): FriendsView {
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
  };
}

function words(overrides: Partial<FenekAnswer> = {}): FenekAnswer {
  return {
    kind: 'words',
    text: 'Open Mods, find the mod and press Add.',
    link: '/help/mods/',
    title: 'How to add mods',
    action: 'open_mods',
    mark: MARK,
    ...overrides,
  };
}

/** Answers the core's commands; a function answer may throw a problem string. */
function setup(answers: Record<string, (args: unknown) => unknown> = {}) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'friends_state') return view();
      if (cmd === 'fenek_status') return true;
      const answer = answers[cmd];
      if (answer !== undefined) return answer(args);
      return null;
    },
    { shouldMockEvents: true },
  );
  const onOpenView = vi.fn();
  render(
    <FriendsCorner
      snapshot={snapshotFixture()}
      onOpenAccounts={vi.fn()}
      onOpenWorld={vi.fn()}
      onOpenWorlds={vi.fn()}
      onOpenView={onOpenView}
    />,
  );
  return { calls, onOpenView };
}

async function openFenek() {
  fireEvent.click(await screen.findByRole('button', { name: /Friends and chats/ }));
  const panel = screen.getByRole('region', { name: 'Friends and chats' });
  fireEvent.click(await within(panel).findByRole('button', { name: /^Fenek/ }));
  await within(panel).findByRole('list', { name: 'Fenek' });
  return panel;
}

function ask(panel: HTMLElement, text: string) {
  const box = within(panel).getByRole('textbox', { name: 'Ask Fenek' });
  fireEvent.change(box, { target: { value: text } });
  fireEvent.keyDown(box, { key: 'Enter' });
}

beforeEach(() => {
  window.localStorage.clear();
});

describe('Fenek in Friends', () => {
  it('is pinned among the chats and greets with a tip, even with no friends yet', async () => {
    setup();
    const panel = await openFenek();
    expect(within(panel).getByText(/can get things wrong/)).toBeVisible();
    expect(within(panel).getByText(/Hi! I'm Fenek/)).toBeVisible();
    fireEvent.click(within(panel).getByRole('button', { name: 'Got it' }));
    expect(within(panel).queryByText(/can get things wrong/)).toBeNull();
    expect(window.localStorage.getItem('fenek.tipSeen')).toBe('1');
  });

  it('asks with the latest turns, shows the answer as text with its button and help page', async () => {
    const { calls, onOpenView } = setup({
      fenek_ask: () => words({ text: HOSTILE }),
    });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    expect(await within(panel).findByText(HOSTILE)).toBeVisible();
    expect(document.querySelector('img[src="x"], script')).toBeNull();
    expect(calls.find((c) => c.cmd === 'fenek_ask')?.args).toEqual({
      text: 'How do I add mods?',
      lang: 'en',
      earlier: [],
    });
    fireEvent.click(within(panel).getByRole('button', { name: 'Open Mods' }));
    expect(onOpenView).toHaveBeenCalledWith('mods');
  });

  it('opens the help page through the core and keeps the conversation on the device', async () => {
    const { calls } = setup({ fenek_ask: () => words() });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    fireEvent.click(await within(panel).findByRole('button', { name: 'Help: How to add mods' }));
    expect(calls.find((c) => c.cmd === 'fenek_open_help')?.args).toEqual({ path: '/help/mods/' });
    const kept = loadConversation(ME.id);
    expect(kept.lines.map((l) => [l.who, l.text, l.mark])).toEqual([
      ['player', 'How do I add mods?', ''],
      ['fenek', 'Open Mods, find the mod and press Add.', MARK],
    ]);
    // The next question takes them with it.
    ask(panel, 'And shaders?');
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'fenek_ask')).toHaveLength(2);
    });
    expect(calls.filter((c) => c.cmd === 'fenek_ask')[1]?.args).toEqual({
      text: 'And shaders?',
      lang: 'en',
      earlier: [
        { who: 'player', text: 'How do I add mods?', mark: '' },
        { who: 'fenek', text: 'Open Mods, find the mod and press Add.', mark: MARK },
      ],
    });
  });

  it('puts a refused question back in the field and says why', async () => {
    setup({
      fenek_ask: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core's problem code, as IPC rejects
        throw 'limit';
      },
    });
    const panel = await openFenek();
    ask(panel, 'One more?');
    expect(await within(panel).findByRole('alert')).toHaveTextContent(/questions for today/);
    expect(within(panel).getByRole('textbox', { name: 'Ask Fenek' })).toHaveValue('One more?');
    expect(loadConversation(ME.id).lines).toEqual([]);
  });

  it('never sends what looks like a code', async () => {
    const { calls } = setup();
    const panel = await openFenek();
    ask(panel, 'my code is 123456');
    expect(await within(panel).findByRole('alert')).toHaveTextContent(/code or a password/);
    expect(calls.some((c) => c.cmd === 'fenek_ask')).toBe(false);
  });

  it('reports the last answer with its question, once', async () => {
    const { calls } = setup({ fenek_ask: () => words() });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    await within(panel).findByRole('button', { name: 'Open Mods' });
    fireEvent.click(within(panel).getByRole('button', { name: 'Fenek chat actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Report the last answer/ }));
    expect(await within(panel).findByText(/team will check/)).toBeVisible();
    expect(calls.find((c) => c.cmd === 'fenek_report')?.args).toEqual({
      question: 'How do I add mods?',
      answer: words(),
    });
    expect(reportable(loadConversation(ME.id).lines)).toBeNull();
  });

  it('opens with a question another screen wrote in', async () => {
    setup();
    await screen.findByRole('button', { name: /Friends and chats/ });
    act(() => {
      askFenek('Minecraft 1.21.1 fabric. My game stopped. What should I do?');
    });
    const panel = await screen.findByRole('region', { name: 'Friends and chats' });
    expect(await within(panel).findByRole('textbox', { name: 'Ask Fenek' })).toHaveValue(
      'Minecraft 1.21.1 fabric. My game stopped. What should I do?',
    );
  });
  it("keeps the answer the crash card handed over, shown but never sent as Fenek's", async () => {
    const { calls } = setup({ fenek_ask: () => words() });
    await screen.findByRole('button', { name: /Friends and chats/ });
    act(() => {
      askFenek('My game stopped. What should I do?', 'Turn Sodium off.');
    });
    const panel = await screen.findByRole('region', { name: 'Friends and chats' });
    expect(await within(panel).findByText('Turn Sodium off.')).toBeVisible();
    const kept = loadConversation(ME.id);
    expect(kept.lines.map((l) => [l.who, l.text, l.mark])).toEqual([
      ['fenek', 'Turn Sodium off.', ''],
    ]);
    // Taken once: the chat opened again does not add it twice.
    expect(handed()).toBeNull();
    // A hand-over too long for an answer is dropped.
    askFenek('x', 'y'.repeat(701));
    expect(handed()?.said).toBe('');
    takeHanded(handed() ?? { question: '', said: '' });
    // The next question goes without it.
    ask(panel, 'Is that all?');
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'fenek_ask')).toBe(true);
    });
    expect(calls.find((c) => c.cmd === 'fenek_ask')?.args).toMatchObject({ earlier: [] });
  });
});

describe('the conversation kept on the device', () => {
  it('drops what does not fit', () => {
    window.localStorage.setItem(
      KEY,
      JSON.stringify({
        started: 5,
        lines: [
          { who: 'player', text: 'Hi', at: 1, kind: 'words' },
          { who: 'system', text: 'x', at: 2, kind: 'words' },
          { who: 'player', text: 'x'.repeat(501), at: 3, kind: 'words' },
          {
            who: 'fenek',
            text: 'Hello',
            at: 4,
            kind: 'words',
            link: 'https://evil.example/help/',
            title: 'x',
            action: 'run',
            mark: 'zz',
          },
          { who: 'fenek', text: 'secret', at: 5, kind: 'safety', mark: MARK },
        ],
      }),
    );
    const kept = loadConversation(ME.id);
    expect(kept.started).toBe(5);
    expect(kept.lines.map((l) => [l.who, l.text, l.link, l.action, l.mark])).toEqual([
      ['player', 'Hi', '', '', ''],
      ['fenek', 'Hello', '', '', ''],
      ['fenek', '', '', '', ''],
    ]);
    // Fenek's words go along only with the service's mark.
    expect(earlierTurns(kept.lines)).toEqual([{ who: 'player', text: 'Hi', mark: '' }]);
    window.localStorage.setItem(KEY, '{not json');
    expect(loadConversation(ME.id, 9)).toEqual({ started: 9, lines: [] });
  });
});
