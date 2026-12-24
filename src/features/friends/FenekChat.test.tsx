import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppSnapshot, FenekAct, FenekAnswer, FriendsView, ModsHit } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { runGuide } from '../../app/guide';
import { FriendsCorner } from './FriendsCorner';
import {
  askFenek,
  asksHelped,
  earlierTurns,
  handed,
  loadConversation,
  takeHanded,
} from './fenekStore';

// The guide looks for the launcher's screens for seconds; the chat only hands it the way.
vi.mock('../../app/guide', async (real) => ({
  ...(await real<typeof import('../../app/guide')>()),
  runGuide: vi.fn(() => Promise.resolve(true)),
}));

const ME = { id: '00000000-0000-4000-8000-000000000001', nick: 'Steve_2' };
const MARK = '0123456789abcdef0123456789abcdef';
const KEY = `fenek.chat.${ME.id}`;
const HOSTILE = '<img src=x onerror="alert(1)"><script>alert(2)</script>';

/** The word of a counted step. */
function step(args: unknown): string {
  return (args as { step: string }).step;
}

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
function setup(
  answers: Record<string, (args: unknown) => unknown> = {},
  snapshot: AppSnapshot = snapshotFixture(),
) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'friends_state') return view();
      if (cmd === 'fenek_status') return true;
      if (cmd === 'get_app_snapshot') return snapshot;
      const answer = answers[cmd];
      if (answer !== undefined) return answer(args);
      return null;
    },
    { shouldMockEvents: true },
  );
  const onOpenView = vi.fn();
  const onOpenProject = vi.fn();
  render(
    <FriendsCorner
      snapshot={snapshot}
      onOpenProject={onOpenProject}
      onOpenAccounts={vi.fn()}
      onOpenWorld={vi.fn()}
      onOpenWorlds={vi.fn()}
      onOpenView={onOpenView}
    />,
  );
  return { calls, onOpenView, onOpenProject };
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

  it('shows the screen an answer names: the chat closes and the part is ringed', async () => {
    const { calls } = setup({
      fenek_ask: () =>
        words({ action: 'open_settings', show: { screen: 'settings', ring: 'language' } }),
      fenek_show_way: () => ({
        launcher: 'settings',
        open: [{ nav: 'settings' }],
        ring: { tab: 'settings.sections.language', starts: true },
      }),
    });
    const panel = await openFenek();
    ask(panel, 'How do I change the language?');
    const show = await within(panel).findByRole('button', { name: 'Show me: Settings › Language' });
    expect(calls.find((c) => c.cmd === 'fenek_show_way')?.args).toEqual({
      shot: { screen: 'settings', ring: 'language' },
    });
    // The screen's button stands in for the plain "Open Settings".
    expect(within(panel).queryByRole('button', { name: 'Open Settings' })).toBeNull();
    fireEvent.click(show);
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Friends and chats' })).toBeNull();
    });
    expect(runGuide).toHaveBeenCalledWith([{ nav: 'settings' }], {
      tab: 'settings.sections.language',
      starts: true,
    });
    expect(loadConversation(ME.id).lines[1]?.show).toEqual({
      screen: 'settings',
      ring: 'language',
    });
  });

  it('does what an answer offers on a press, and undoes it', async () => {
    const theme = snapshotFixture().settings.theme;
    const { calls } = setup({
      fenek_ask: () =>
        words({ action: '', link: '', title: '', act: { kind: 'theme', value: 'dark' } }),
      set_app_settings: () => snapshotFixture().settings,
    });
    const panel = await openFenek();
    ask(panel, 'Make it dark');
    fireEvent.click(await within(panel).findByRole('button', { name: 'Do it' }));
    const undo = await within(panel).findByRole('button', { name: 'Undo' });
    const sets = () =>
      calls
        .filter((c) => c.cmd === 'set_app_settings')
        .map((c) => (c.args as { request: { payload: unknown } }).request.payload);
    expect(sets()).toEqual([{ theme: 'dark' }]);
    fireEvent.click(undo);
    expect(await within(panel).findByRole('button', { name: 'Do it' })).toBeVisible();
    expect(sets()).toEqual([{ theme: 'dark' }, { theme }]);
  });

  /** The catalog's row of a project. */
  const hit = (over: Partial<ModsHit>): ModsHit => ({
    id: 'p1',
    kind: 'mod',
    slug: 'sodium',
    title: 'Sodium',
    summary: 'Makes the game faster.',
    icon: null,
    downloads: 5,
    status: 'ready',
    updated: 1_760_000_000,
    author: 'IMS',
    sources: ['modrinth'],
    loaders: ['fabric'],
    categoryIds: [],
    cover: null,
    ...over,
  });
  /** A search that answers with the row whose slug it asks for. */
  const search =
    (...hits: ModsHit[]) =>
    (args: unknown) => {
      const { text } = (args as { query: { text: string } }).query;
      const found = hits.filter((h) => h.slug === text);
      return { total: found.length, hits: found };
    };
  const HORROR = {
    kind: 'mod' as const,
    slug: 'fenek-horror',
    title: 'Fenek Horror: The Mirage Stalker — Survival Horror',
  };
  const PICTURE = `https://files-mods.lapi.sh/i/${'a'.repeat(64)}.jpg`;
  const VERSIONS = [
    {
      id: 'v1',
      projectId: 'p1',
      number: '0.6.0',
      name: 'Sodium 0.6.0',
      changelog: [],
      channel: 'release',
      published: 1_760_000_000,
      downloads: 100,
      saved: 'none',
      games: ['1.21.1'],
      loaders: ['fabric'],
      files: [
        {
          name: 'sodium.jar',
          size: 1024,
          sha256: null,
          primary: true,
          url: null,
          held: false,
          checked: false,
        },
      ],
      dependencies: [],
      goneAt: null,
      source: null,
      phone: [],
      pcOnly: [],
    },
  ];

  it('says when a project fits none of the installations and keeps its page', async () => {
    const { onOpenProject } = setup({
      fenek_ask: () =>
        words({
          action: '',
          project: { kind: 'mod', slug: 'sodium', title: 'Sodium' },
          act: { kind: 'install', value: '' },
        }),
      mods_search: search(hit({})),
      mods_versions: () => [],
    });
    const panel = await openFenek();
    ask(panel, 'Install sodium');
    fireEvent.click(await within(panel).findByRole('button', { name: 'Install Sodium' }));
    expect(
      await within(panel).findByText("Sodium doesn't fit any of your installations"),
    ).toBeVisible();
    // The card is the offer: there is no second one to "Do it".
    expect(within(panel).queryByRole('button', { name: 'Do it' })).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Details' }));
    expect(onOpenProject).toHaveBeenCalledWith({ kind: 'mod', slug: 'sodium' });
  });

  it('asks to choose an installation and lists only those the project fits', async () => {
    const survival = instanceFixture({
      id: 'survival',
      displayName: 'Survival',
      loader: { kind: 'fabric', version: '0.16.14' },
    });
    const plain = instanceFixture({ id: 'plain', displayName: 'Plain' });
    setup(
      {
        fenek_ask: () =>
          words({ action: '', project: { kind: 'mod', slug: 'sodium', title: 'Sodium' } }),
        mods_search: search(hit({})),
        mods_versions: () => VERSIONS,
      },
      { ...snapshotFixture(), instances: [plain, survival] },
    );
    const panel = await openFenek();
    ask(panel, 'What is sodium?');
    fireEvent.click(await within(panel).findByRole('button', { name: 'Install Sodium' }));
    fireEvent.click(await within(panel).findByRole('button', { name: 'Choose an installation' }));
    expect(within(panel).queryByRole('menuitem', { name: /Plain/ })).toBeNull();
    fireEvent.click(within(panel).getByRole('menuitem', { name: /Survival/ }));
    expect(await screen.findByRole('dialog')).toBeVisible();
  });

  it('shows a project as a card with its picture, short name and what it is', async () => {
    const { onOpenProject } = setup({
      fenek_ask: () => words({ project: HORROR }),
      mods_search: search(
        hit({ ...HORROR, cover: PICTURE, sources: ['studio'], pitch: 'Something hunts you.' }),
      ),
    });
    const panel = await openFenek();
    ask(panel, 'Send the card of fenek horror');
    const card = await within(panel).findByRole('article', { name: 'Fenek Horror' });
    expect(await within(card).findByText('Something hunts you.')).toBeVisible();
    expect(card.querySelector('img')).toHaveAttribute('src', PICTURE);
    expect(card).toHaveTextContent('Mod · Fenek Studio');
    expect(within(card).getByRole('button', { name: 'Install Fenek Horror' })).toBeVisible();
    // The project's card stands in for a plain "Open Mods".
    expect(screen.queryByRole('button', { name: 'Open Mods' })).toBeNull();
    fireEvent.click(within(card).getByRole('button', { name: 'Details' }));
    expect(onOpenProject).toHaveBeenCalledWith({ kind: 'mod', slug: 'fenek-horror' });
  });

  it('lists what Fenek recommends, three at most, kept with the conversation', async () => {
    const LAND = { kind: 'world' as const, slug: 'fenek-land', title: 'Fenek Land — Islands' };
    const odd = { kind: 'mod' as const, slug: '../x', title: 'Odd' };
    const { onOpenProject } = setup({
      fenek_ask: () => words({ action: '', link: '', cards: [HORROR, odd, LAND, HORROR] }),
      mods_search: search(hit({ ...LAND, summary: 'A kingdom in the sea.' })),
    });
    const panel = await openFenek();
    ask(panel, 'Give me something from the studio');
    expect(await within(panel).findByText('A kingdom in the sea.')).toBeVisible();
    // The catalog did not find the first one: its name and Install stay.
    expect(within(panel).getByRole('button', { name: 'Install Fenek Horror' })).toBeVisible();
    expect(within(panel).queryByText('Odd')).toBeNull();
    // A map's page tells how to add it.
    fireEvent.click(within(panel).getByRole('button', { name: 'Install Fenek Land' }));
    await waitFor(() => {
      expect(onOpenProject).toHaveBeenCalledWith({ kind: 'world', slug: 'fenek-land' });
    });
    const kept = JSON.parse(window.localStorage.getItem(KEY) ?? '{}') as {
      lines: { cards: unknown[] }[];
    };
    expect(kept.lines.at(-1)?.cards).toEqual([HORROR, LAND]);
  });

  it('drops an action that is not ours', async () => {
    setup({
      fenek_ask: () => words({ act: { kind: 'delete_world', value: '' } as unknown as FenekAct }),
    });
    const panel = await openFenek();
    ask(panel, 'Delete my world');
    expect(await within(panel).findByText(/Open Mods, find the mod/)).toBeVisible();
    expect(within(panel).queryByRole('button', { name: 'Do it' })).toBeNull();
  });

  it('shows no screen button when this launcher does not show that screen', async () => {
    setup({
      fenek_ask: () => words({ show: { screen: 'gone', ring: 'x' } }),
      fenek_show_way: () => null,
    });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    expect(await within(panel).findByRole('button', { name: 'Open Mods' })).toBeVisible();
    expect(within(panel).queryByRole('button', { name: /^Show me/ })).toBeNull();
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

  it('sends an answer that did not help with what was wrong, and asks for another', async () => {
    let asked = 0;
    const { calls } = setup({
      fenek_ask: () => {
        asked += 1;
        return words({ text: `Answer ${String(asked)}.` });
      },
    });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    fireEvent.click(await within(panel).findByRole('button', { name: 'No' }));
    expect(
      calls.find((c) => c.cmd === 'stats_fenek' && step(c.args) === 'helped_no'),
    ).toBeDefined();
    // Nothing goes to the team before the player says what was wrong.
    expect(calls.some((c) => c.cmd === 'fenek_report')).toBe(false);
    expect(within(panel).getByRole('button', { name: 'Off topic' })).toHaveFocus();
    fireEvent.click(within(panel).getByRole('button', { name: "Didn't work" }));
    const again = await within(panel).findByRole('button', { name: 'Try another answer' });
    expect(within(panel).getByText('Sent to the team')).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'fenek_report').map((c) => c.args)).toEqual([
      {
        question: 'How do I add mods?',
        answer: words({ text: 'Answer 1.' }),
        reason: 'not_worked',
        lang: 'en',
      },
    ]);
    fireEvent.click(again);
    expect(await within(panel).findByText('Answer 2.')).toBeVisible();
    const last = calls.filter((c) => c.cmd === 'fenek_ask').at(-1)?.args as { text: string };
    expect(last.text).toMatch(/Try another answer/);
    // The row stands under the last answer alone.
    expect(within(panel).getAllByRole('button', { name: 'No' })).toHaveLength(1);
    expect(within(panel).queryByText('Sent to the team')).toBeNull();
  });

  it('sends what was wrong once, however often it is pressed', async () => {
    let done: (() => void) | undefined;
    const { calls } = setup({
      fenek_ask: () => words(),
      fenek_report: () =>
        new Promise<null>((resolve) => {
          done = () => {
            resolve(null);
          };
        }),
    });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    fireEvent.click(await within(panel).findByRole('button', { name: 'No' }));
    fireEvent.click(within(panel).getByRole('button', { name: "Didn't work" }));
    const other = within(panel).getByRole('button', { name: 'Off topic' });
    expect(other).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(other);
    expect(calls.filter((c) => c.cmd === 'fenek_report')).toHaveLength(1);
    done?.();
    expect(await within(panel).findByText('Sent to the team')).toBeVisible();
  });

  it('keeps the question being written when another answer cannot be asked for', async () => {
    let asked = 0;
    setup({
      fenek_ask: () => {
        asked += 1;
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core's problem code, as IPC rejects
        if (asked > 1) throw 'limit';
        return words();
      },
    });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    fireEvent.click(await within(panel).findByRole('button', { name: 'No' }));
    fireEvent.click(within(panel).getByRole('button', { name: 'Hard to follow' }));
    const again = await within(panel).findByRole('button', { name: 'Try another answer' });
    const field = within(panel).getByRole('textbox', { name: 'Ask Fenek' });
    fireEvent.change(field, { target: { value: 'And shaders?' } });
    fireEvent.click(again);
    expect(await within(panel).findByRole('alert')).toHaveTextContent(/questions for today/);
    expect(field).toHaveValue('And shaders?');
    expect(within(panel).getByRole('button', { name: 'Try another answer' })).toBeVisible();
  });

  it('puts "Did this help?" away on a yes, and sends nothing to the team', async () => {
    const { calls } = setup({ fenek_ask: () => words() });
    const panel = await openFenek();
    ask(panel, 'How do I add mods?');
    fireEvent.click(await within(panel).findByRole('button', { name: 'Yes' }));
    expect(within(panel).queryByText('Did this help?')).toBeNull();
    expect(
      calls.find((c) => c.cmd === 'stats_fenek' && step(c.args) === 'helped_yes'),
    ).toBeDefined();
    expect(calls.some((c) => c.cmd === 'fenek_report')).toBe(false);
    const { lines } = loadConversation(ME.id);
    expect(lines.at(-1)?.helped).toBe('yes');
    expect(asksHelped(lines, lines.length - 1)).toBe(false);
  });

  it('asks whether it helped only under an answer in its own words', async () => {
    setup({ fenek_ask: () => words({ kind: 'safety', text: '', mark: '' }) });
    const panel = await openFenek();
    ask(panel, 'x');
    expect(await within(panel).findByText(/adult you trust/)).toBeVisible();
    expect(within(panel).queryByText('Did this help?')).toBeNull();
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
