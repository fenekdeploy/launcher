import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  type AppSnapshot,
  FENEK_PROBLEMS,
  type FenekAct,
  type FenekAnswer,
  type FenekProblem,
  type FenekReply,
  type FriendsView,
  type ModsHit,
} from '../../lib/contracts';
import { strings } from '../../lib/strings';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { runGuide } from '../../app/guide';
import { allowPadMode } from '../gamepad/mode/padMode';
import { FriendsCorner } from './FriendsCorner';
import {
  askFenek,
  asksHelped,
  clearConversation,
  earlierTurns,
  handed,
  loadConversation,
  shownLines,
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
      const answer = answers[cmd];
      if (answer !== undefined) return answer(args);
      if (cmd === 'friends_state') return view();
      if (cmd === 'fenek_status') return true;
      if (cmd === 'get_app_snapshot') return snapshot;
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
      await within(panel).findByText("Sodium doesn't work with any of your installations"),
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

  describe('every action and refusal', () => {
    const own = strings.friends.fenek;
    const HASH = 'a'.repeat(64);
    const SWITCHES: FenekAct['kind'][] = [
      'smooth_play',
      'gamepad',
      'compat_mode',
      'chat_sound',
      'notifications',
      'launcher_gamepad',
      'fullscreen',
      'console',
      'own_game_settings',
      'start_with_system',
      'discord_status',
      'metered',
    ];
    const install = instanceFixture();
    const base = snapshotFixture();
    /** The core's answers to what the actions ask. */
    const core: Record<string, (args: unknown) => unknown> = {
      mods_content: () => ({
        items: [{ folder: 'mods', name: 'sodium.jar', title: 'Sodium', path: 'p', enabled: true }],
      }),
      mods_updates: () => [],
      mods_share: () => ({ code: 'FENEK-7K2M' }),
      instance_duplicate: () => ({ ...install, id: 'copy', displayName: 'Survival (copy)' }),
      check_for_update: () => ({ phase: 'idle', version: null }),
      export_diagnostics: () => ({ saved: true }),
      instance_saves: () => ({ worlds: [{ name: 'Fox Valley', folder: 'fox' }] }),
      skins_wardrobe: () => ({ items: [], worn: { skin: null, cape: null } }),
      mc_skin_state: () => ({
        account: { id: 'm', name: 'Steve_2' },
        capes: [{ id: 'c', name: 'Migrator', worn: false }],
      }),
      skins_decor_mine: () => ({ worn: [], open: [], trophies: [] }),
      skins_decor_catalog: () => ({
        items: [
          { id: 'fox_ears', slot: 'head', unlock: 'free', preview: HASH },
          { id: 'flower_crown', slot: 'head', unlock: 'reward', preview: HASH },
        ],
      }),
    };

    /** Asks once for each action and presses what each card offers. */
    async function offer(acts: readonly FenekAct[], snapshot: AppSnapshot = base) {
      const queue = [...acts];
      setup(
        {
          ...core,
          fenek_ask: () => {
            const next = queue.shift();
            return words({
              text: 'I can do that for you.',
              action: '',
              link: '',
              title: '',
              ...(next === undefined ? {} : { act: next }),
            });
          },
        },
        snapshot,
      );
      const panel = await openFenek();
      let failed = 0;
      for (let n = 1; n <= acts.length; n += 1) {
        ask(panel, 'Do it for me');
        await waitFor(() => {
          expect(within(panel).getAllByText('I can do that for you.')).toHaveLength(n);
        });
        // Those that failed keep the button to try again.
        const left = within(panel).queryAllByRole('button', { name: own.act.doIt });
        if (left.length === failed) continue;
        const button = left[left.length - 1] as HTMLElement;
        fireEvent.click(button);
        await waitFor(() => {
          expect(!button.isConnected || button.getAttribute('aria-busy') === null).toBe(true);
        });
        if (button.isConnected) failed += 1;
      }
      return panel;
    }

    const parts = <T,>(list: readonly T[], size: number) =>
      Array.from({ length: Math.ceil(list.length / size) }, (_, i) =>
        list.slice(i * size, (i + 1) * size),
      );

    it.each(['on', 'off'] as const)('turns every switch %s', async (value) => {
      // The other way round now, so that each of them has something to do.
      const now = value === 'off';
      const instance = instanceFixture({
        smooth: now ? ({} as never) : null,
        gamepad: now ? ({} as never) : null,
        compat: now ? {} : null,
        fullscreen: now,
        openConsole: now,
        ownGameSettings: now,
      });
      allowPadMode(now);
      const panel = await offer(
        SWITCHES.map((kind) => ({ kind, value })),
        {
          ...base,
          instances: [instance],
          settings: {
            ...base.settings,
            selectedInstanceId: instance.id,
            chatSound: now,
            chatNotifications: now,
            startWithSystem: now,
            discordPresence: now,
            metered: now,
          },
        },
      );
      expect(within(panel).getAllByText(own.act.done)).toHaveLength(SWITCHES.length);
      allowPadMode(true);
    });

    const STAYING: FenekAct[] = [
      { kind: 'language', value: 'de' },
      { kind: 'memory', value: '4096' },
      { kind: 'memory', value: 'auto' },
      { kind: 'java', value: '21' },
      { kind: 'disable_mod', value: 'Sodium' },
      { kind: 'enable_mod', value: 'Sodium' },
      { kind: 'enable_mod', value: 'Unknown mod' },
      { kind: 'repair', value: '' },
      { kind: 'open_folder', value: 'game' },
      { kind: 'open_folder', value: 'mods' },
      { kind: 'graphics', value: 'vulkan' },
      { kind: 'graphics', value: 'opengl' },
      { kind: 'graphics', value: 'game' },
      { kind: 'update_mods', value: '' },
      { kind: 'copy_installation', value: '' },
      { kind: 'window_size', value: '1920x1080' },
      { kind: 'rename_installation', value: 'Fox house' },
      { kind: 'during_game', value: 'keep_open' },
      { kind: 'during_game', value: 'close_launcher' },
      { kind: 'launcher_update', value: '' },
      { kind: 'backup_installation', value: '' },
      { kind: 'pack_code', value: '' },
      { kind: 'diagnostics', value: '' },
      { kind: 'wear_cosmetic', value: 'Unknown hat' },
      { kind: 'wear_cape', value: 'Migrator' },
      { kind: 'wear_cape', value: 'Unknown cape' },
      { kind: 'backup_world', value: 'Fox Valley' },
      { kind: 'backup_world', value: 'Unknown world' },
    ];
    /** What opens another screen: the chat may close under it. */
    const LEAVING: FenekAct[] = [
      { kind: 'crash_window', value: '' },
      { kind: 'invite_friends', value: '' },
      { kind: 'bring_in', value: '' },
      { kind: 'new_installation', value: '1.21.1' },
      { kind: 'new_installation', value: '1.21.1 fabric' },
    ];
    it.each(
      [...parts(STAYING, 6), ...LEAVING.map((act) => [act])].map((acts) => ({
        acts,
        kinds: acts.map((a) => a.kind).join(', '),
      })),
    )('does $kinds', async ({ acts }) => {
      const instance = instanceFixture({
        graphics: { offered: true },
      });
      await offer(acts, {
        ...base,
        instances: [instance],
        settings: { ...base.settings, selectedInstanceId: instance.id },
      });
      // Only what names nothing the player has is refused.
      const refused = acts.filter((a) => a.value.startsWith('Unknown')).length;
      expect(screen.queryAllByRole('button', { name: own.act.doIt })).toHaveLength(refused);
    });

    it('says what it needs an installation for when there is none', async () => {
      const panel = await offer([{ kind: 'repair', value: '' }]);
      expect(within(panel).getByText(own.act.noInstallations)).toBeVisible();
    });

    it('says that this game draws one way', async () => {
      const instance = instanceFixture();
      const panel = await offer([{ kind: 'graphics', value: 'vulkan' }], {
        ...base,
        instances: [instance],
        settings: { ...base.settings, selectedInstanceId: instance.id },
      });
      expect(within(panel).getByText(own.act.graphicsNotOffered)).toBeVisible();
    });

    it('says every refusal in its own words', async () => {
      let refusal: FenekProblem = 'network';
      setup({
        fenek_ask: () => {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core's problem code, as IPC rejects
          throw refusal;
        },
      });
      const panel = await openFenek();
      // "Away" puts the field aside: the last one.
      for (const problem of [...FENEK_PROBLEMS.filter((p) => p !== 'away'), 'away' as const]) {
        refusal = problem;
        ask(panel, 'One more?');
        expect((await within(panel).findAllByText(own.problems[problem]))[0]).toBeVisible();
      }
    });

    it('opens every screen its answers name', async () => {
      const actions = Object.keys(own.actions) as FenekAnswer['action'][];
      const queue = [...actions];
      setup({ fenek_ask: () => words({ action: queue.shift() ?? '' }) });
      const panel = await openFenek();
      for (const action of actions) {
        ask(panel, 'Where is it?');
        expect(
          await within(panel).findByRole('button', {
            name: own.actions[action as keyof typeof own.actions],
          }),
        ).toBeVisible();
      }
    });

    it('clears the conversation after a question', async () => {
      setup({ fenek_ask: () => words() });
      const panel = await openFenek();
      ask(panel, 'How do I add mods?');
      await within(panel).findByText('Open Mods, find the mod and press Add.');
      fireEvent.click(within(panel).getByRole('button', { name: own.menu }));
      fireEvent.click(await screen.findByRole('menuitem', { name: own.clear }));
      expect(within(panel).getByText(own.clearAsk)).toBeVisible();
      fireEvent.click(within(panel).getByRole('button', { name: own.clearYes }));
      expect(loadConversation(ME.id).lines).toEqual([]);
    });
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

  it("shows the team's reply as the team's, marks it read and lets it be cleared", async () => {
    const reply: FenekReply = {
      id: 7,
      report: true,
      question: 'The game closes?',
      text: `Give it more memory. ${HOSTILE}`,
      show: { screen: 'instance-settings', ring: 'memory' },
      at: 1_790_000_000,
      seen: false,
    };
    const { calls } = setup({
      friends_state: () => ({ ...view(), unread: 1, fenekReplies: [reply] }),
      fenek_show_way: () => ({
        launcher: 'settings',
        open: [{ nav: 'settings' }],
        ring: { tab: 'settings.sections.language', starts: true },
      }),
    });
    fireEvent.click(await screen.findByRole('button', { name: /Friends and chats, 1 unread/ }));
    const panel = screen.getByRole('region', { name: 'Friends and chats' });
    const row = await within(panel).findByRole('button', { name: /^Fenek/ });
    expect(row).toHaveTextContent('Fenek team: Give it more memory.');
    expect(calls.some((c) => c.cmd === 'fenek_replies_seen')).toBe(false);

    fireEvent.click(row);
    const list = await within(panel).findByRole('list', { name: 'Fenek' });
    const card = within(list).getByText('Fenek team').closest('li') ?? list;
    expect(within(card).getByText('Reply to your complaint')).toBeVisible();
    expect(within(card).getByText('The game closes?')).toBeVisible();
    expect(within(card).getByText(reply.text)).toBeVisible();
    expect(document.querySelector('img[src="x"], script')).toBeNull();
    expect(await within(card).findByRole('button', { name: 'Show me: Language' })).toBeVisible();
    expect(within(card).queryByText('Did this help?')).toBeNull();
    expect(calls.filter((c) => c.cmd === 'fenek_replies_seen').map((c) => c.args)).toEqual([
      { at: reply.at },
    ]);

    // Cleared with the conversation, it stays away; a newer one comes.
    const cleared = clearConversation(ME.id, [reply]);
    const newer = { ...reply, id: 8, at: reply.at + 1 };
    expect(shownLines(cleared, [reply, newer])).toEqual([{ at: newer.at * 1000, reply: newer }]);
    expect(loadConversation(ME.id).cleared).toBe(reply.at);
  });

  it('shows a message the team sent first as written by people', async () => {
    const message: FenekReply = {
      id: -3,
      report: false,
      question: '',
      text: `Friends work again. ${HOSTILE}`,
      show: null,
      at: 1_790_000_000,
      seen: false,
    };
    setup({ friends_state: () => ({ ...view(), unread: 1, fenekReplies: [message] }) });
    const panel = await openFenek();
    const list = await within(panel).findByRole('list', { name: 'Fenek' });
    const card = within(list).getByText('Fenek team').closest('li') ?? list;
    expect(within(card).getByText('Written by people, not a bot')).toBeVisible();
    expect(within(card).queryByText('Reply to your complaint')).toBeNull();
    expect(within(card).getByText(message.text)).toBeVisible();
    expect(document.querySelector('img[src="x"], script')).toBeNull();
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
    expect(loadConversation(ME.id, 9)).toEqual({ started: 9, lines: [], cleared: 0 });
  });
});
