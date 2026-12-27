import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  AppInfo,
  AppSnapshot,
  ContentItem,
  ContentView,
  ContentWork,
  InstanceSummary,
  ModsHit,
  ModsPlan,
  ModsSearchPage,
  ModsSearchQuery,
  ModsVersion,
  MutationRequest,
} from '../lib/contracts';
import { appStore } from '../lib/store';
import { setLanguage } from '../lib/strings';
import { appInfoFixture, instanceFixture, snapshotFixture } from '../test/fixtures';
import { App } from './App';
import { forgetReleases } from '../features/mods/gameVersions';
import { forgetRecentQueries, rememberQuery } from './recentQueries';

interface Options {
  info?: AppInfo;
  /** Mods folders by installation. */
  content?: Record<string, ContentItem[]>;
  /** The catalog's answer to a search text. */
  search?: (text: string) => ModsSearchPage | Promise<ModsSearchPage>;
  /** A link from the site waiting in the core, taken once. */
  siteLink?: unknown;
  /** A screenshot the game's [To a friend] asked the friends window for, taken once. */
  gameShot?: unknown;
  /** "Invite friends" pressed in the game's own menu, taken once. */
  gameInvite?: boolean | undefined;
  /** The screenshots folders. */
  gallery?: unknown;
  /** Releases of the game in the version list. */
  releases?: string[];
  /** Mods that need a mod being turned off. */
  neededBy?: string[];
  /** A catalog project's versions. */
  versions?: ModsVersion[];
  /** What adding a version brings; ready when left out. */
  plan?: Partial<ModsPlan>;
}

// Test-only fake backend. Production code always talks to the real Rust core.
function backend(initial: AppSnapshot, options: Options = {}) {
  let snapshot = initial;
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      switch (cmd) {
        case 'get_app_snapshot':
          return snapshot;
        case 'get_app_info':
          return options.info ?? appInfoFixture;
        case 'set_app_settings': {
          const { request } = args as {
            request: MutationRequest<Partial<AppSnapshot['settings']>>;
          };
          snapshot = {
            ...snapshot,
            revision: snapshot.revision + 1,
            settings: { ...snapshot.settings, ...request.payload },
          };
          return snapshot.settings;
        }
        case 'mods_content': {
          const { instanceId } = args as { instanceId: string };
          const view: ContentView = {
            items: options.content?.[instanceId] ?? [],
            worlds: [],
            pack: null,
          };
          return view;
        }
        case 'mods_harmful':
        case 'mods_identify':
          return [];
        case 'mods_search': {
          const { query } = args as { query: ModsSearchQuery };
          return options.search?.(query.text) ?? { total: 0, hits: [] };
        }
        case 'mods_project':
          throw new Error('not in this test');
        case 'mods_needed_by':
          return { neededBy: options.neededBy ?? [], unused: [] };
        case 'mods_set_enabled':
          return null;
        case 'mods_versions':
          return options.versions ?? [];
        case 'mods_plan': {
          const ready: ModsPlan = {
            items: [],
            missing: [],
            conflicts: [],
            misfit: null,
            totalBytes: 0,
            approval: null,
            turnOn: [],
            problems: [],
            instead: null,
          };
          return { ...ready, ...options.plan };
        }
        case 'mods_enqueue_content': {
          // The content queue puts it in at once; the store hears it.
          const { request } = args as {
            request: MutationRequest<{ instanceId: string; title: string; work: ContentWork }>;
          };
          const { instanceId, title, work } = request.payload;
          const id = `job-${String(calls.length)}`;
          snapshot = {
            ...snapshot,
            revision: snapshot.revision + 1,
            contentJobs: [
              ...(snapshot.contentJobs ?? []),
              {
                id,
                instanceId,
                kind: work.kind,
                title,
                state: 'done',
                phase: null,
                bytes: 0,
                totalBytes: 0,
                done: 0,
                total: 0,
                failed: 0,
                world: null,
                error: null,
              },
            ],
          };
          queueMicrotask(() => {
            appStore.refresh();
          });
          return id;
        }
        case 'update_instance_settings': {
          const { request } = args as { request: MutationRequest<{ instanceId: string }> };
          return snapshot.instances.find((i) => i.id === request.payload.instanceId) ?? null;
        }
        case 'site_link_take': {
          const link = options.siteLink ?? null;
          options.siteLink = undefined;
          return link;
        }
        case 'game_shot_take': {
          const shot = options.gameShot ?? null;
          options.gameShot = undefined;
          return shot;
        }
        case 'game_invite_take': {
          const asked = options.gameInvite === true;
          options.gameInvite = undefined;
          return asked;
        }
        case 'list_screenshots':
          return options.gallery ?? { installations: [], totalBytes: 0 };
        case 'install_instance':
        case 'repair_instance':
          return { operationId: 'op-1' };
        case 'launch_game':
          return { runId: 'run-1', kind: 'game', state: 'preflight' };
        case 'list_supported_versions':
          return {
            versions: (options.releases ?? []).map((id) => ({
              id,
              versionType: 'release',
              releaseTime: null,
              availability: 'available',
              special: null,
            })),
            fetchedAt: null,
            stale: false,
            error: null,
            latestRelease: null,
            latestSnapshot: null,
          };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  return calls;
}

const SURVIVAL = instanceFixture();
const CREATIVE = instanceFixture({
  id: '1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0',
  displayName: 'Creative',
  health: 'ready',
});

/** A snapshot with these installations, the first one chosen. */
function withInstances(
  instances: InstanceSummary[],
  rest: Partial<AppSnapshot> = {},
  settings: Partial<AppSnapshot['settings']> = {},
): AppSnapshot {
  return snapshotFixture({
    instances,
    settings: {
      ...snapshotFixture().settings,
      selectedInstanceId: instances[0]?.id ?? null,
      ...settings,
    },
    ...rest,
  });
}

function item(overrides: Partial<ContentItem>): ContentItem {
  return {
    path: 'mods/sodium.jar',
    folder: 'mods',
    name: 'sodium.jar',
    world: null,
    enabled: true,
    size: 1,
    directory: false,
    projectId: null,
    versionId: null,
    title: 'Sodium',
    versionNumber: null,
    icon: null,
    dependency: false,
    source: null,
    fromPack: false,
    pinned: false,
    ...overrides,
  };
}

function hit(id: string, title: string): ModsHit {
  return {
    id,
    kind: 'mod',
    slug: id,
    title,
    summary: '',
    icon: null,
    downloads: 1200,
    status: 'ready',
    updated: 0,
    author: null,
    sources: ['modrinth'],
    loaders: [],
    categoryIds: [],
    cover: null,
  };
}

/** The app with its snapshot shown. */
async function ready(): Promise<void> {
  render(<App />);
  await screen.findByRole('region', { name: 'Launch' });
}

function findButton() {
  return screen.getByRole('button', { name: 'Find' });
}

function palette() {
  return screen.queryByRole('dialog', { name: 'Search the launcher' });
}

function field() {
  return screen.getByRole('combobox', { name: 'Search the launcher' });
}

/** The palette's live line: how many rows, and why the catalog was not asked. */
function announced() {
  const dialog = palette();
  if (dialog === null) throw new Error('The palette is closed.');
  return within(dialog).getByRole('status');
}

function press(init: KeyboardEventInit) {
  fireEvent.keyDown(window, { key: 'k', code: 'KeyK', ...init });
}

function type(text: string) {
  fireEvent.change(field(), { target: { value: text } });
}

/** Lets promises (IPC answers) settle while timers are fake. */
async function settle() {
  await act(async () => {
    for (let i = 0; i < 20; i += 1) await Promise.resolve();
  });
}

describe('CommandPalette', () => {
  afterEach(() => {
    vi.useRealTimers();
    setLanguage('en');
    forgetRecentQueries();
    forgetReleases();
  });

  it('shows what the other keyboard layout gives when the text finds nothing', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    // "settings" typed with the other keyboard layout on.
    type('ыуеештпы');
    const dialog = palette();
    if (dialog === null) throw new Error('The palette is closed.');
    expect(
      within(dialog).getByText(
        'Looks like the wrong keyboard layout. Showing results for “settings”.',
      ),
    ).toBeVisible();
    expect(within(dialog).getAllByRole('option')[0]).toHaveAccessibleName('Settings Go');
    expect(announced()).toHaveTextContent(/Showing results for “settings”/);
    // The text as typed, on request: nothing.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Search for “ыуеештпы”' }));
    expect(within(dialog).queryAllByRole('option')).toHaveLength(0);
    expect(within(dialog).queryByText(/Looks like the wrong keyboard/)).toBeNull();
    // Typing again tries the other layout again; text that finds something stays as is.
    type('sett');
    expect(within(dialog).queryByText(/Looks like the wrong keyboard/)).toBeNull();
  });

  it('asks the catalog for the other layout when the text finds nothing there either', async () => {
    const calls = backend(withInstances([SURVIVAL]), {
      search: (text) =>
        text === 'sodium' ? { total: 1, hits: [hit('p-1', 'Sodium')] } : { total: 0, hits: [] },
    });
    await ready();
    press({ ctrlKey: true });
    type('ыщвшгь');
    expect(await screen.findByRole('option', { name: /^Sodium/ })).toBeVisible();
    expect(
      screen.getByText('Looks like the wrong keyboard layout. Showing results for “sodium”.'),
    ).toBeVisible();
    expect(
      calls
        .filter((c) => c.cmd === 'mods_search')
        .map((c) => (c.args as { query: ModsSearchQuery }).query.text),
    ).toEqual(['ыщвшгь', 'sodium']);
  });

  it('offers a new installation of a release typed, and the mods for it', async () => {
    const calls = backend(withInstances([SURVIVAL]), {
      releases: ['1.21.4', '1.21.1'],
      search: () => ({ total: 1, hits: [hit('p-1', 'Sodium')] }),
    });
    await ready();
    press({ ctrlKey: true });
    type('1.21.4');
    const create = await screen.findByRole('option', { name: 'New installation 1.21.4 Create' });
    expect(await screen.findByRole('group', { name: 'Mods for 1.21.4' })).toBeVisible();
    // The last search: on a slow machine the text may be searched as words before the
    // releases arrive, and only then as a release.
    await waitFor(() => {
      const searches = calls.filter((c) => c.cmd === 'mods_search');
      expect(
        (searches.at(-1)?.args as { query: ModsSearchQuery } | undefined)?.query,
      ).toMatchObject({ text: '', game: '1.21.4', sort: 'downloads' });
    });
    // A release the list does not have: no new installation of it.
    type('1.21.9');
    expect(screen.queryByRole('option', { name: /New installation 1.21.9/ })).toBeNull();
    type('1.21.4');
    fireEvent.click(await screen.findByRole('option', { name: 'New installation 1.21.4 Create' }));
    expect(palette()).toBeNull();
    expect(await screen.findByRole('heading', { name: 'New installation' })).toBeVisible();
    expect(create).not.toBeInTheDocument();
  });

  it('opens with Ctrl+K only, and closes with it again', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true, shiftKey: true });
    press({ ctrlKey: true, altKey: true });
    press({ metaKey: true });
    press({ ctrlKey: true, repeat: true });
    expect(palette()).toBeNull();
    press({ ctrlKey: true });
    expect(palette()).toBeVisible();
    expect(palette()).toHaveAttribute('aria-modal', 'true');
    expect(field()).toHaveFocus();
    expect(field()).toHaveAttribute('maxLength', '200');
    expect(findButton()).toHaveAttribute('aria-expanded', 'true');
    // From inside the field too.
    fireEvent.keyDown(field(), { key: 'k', code: 'KeyK', ctrlKey: true });
    expect(palette()).toBeNull();
    expect(findButton()).toHaveAttribute('aria-expanded', 'false');
  });

  it('takes ⌘K on macOS and leaves Ctrl+K to the text fields there', async () => {
    backend(withInstances([SURVIVAL]), { info: { ...appInfoFixture, os: 'macos' } });
    await ready();
    await waitFor(() => {
      expect(findButton()).toHaveAttribute('aria-keyshortcuts', 'Meta+K');
    });
    expect(findButton()).toHaveAttribute('title', 'Find (⌘K)');
    press({ ctrlKey: true });
    expect(palette()).toBeNull();
    press({ metaKey: true });
    expect(palette()).toBeVisible();
    expect(within(palette() as HTMLElement).getAllByText('⌘').length).toBeGreaterThan(0);
  });

  it('never opens over another modal dialog', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    const other = document.createElement('div');
    other.setAttribute('role', 'dialog');
    other.setAttribute('aria-modal', 'true');
    document.body.append(other);
    press({ ctrlKey: true });
    expect(palette()).toBeNull();
    other.remove();
    press({ ctrlKey: true });
    expect(palette()).toBeVisible();
  });

  it('opens from Find, and Escape closes it and gives focus back', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    const find = findButton();
    expect(find).toHaveAttribute('aria-haspopup', 'dialog');
    expect(find).toHaveAttribute('aria-keyshortcuts', 'Control+K');
    expect(find).toHaveAttribute('title', 'Find (Ctrl+K)');
    fireEvent.click(find);
    expect(palette()).toBeVisible();
    expect(field()).toHaveFocus();
    // Tab stays in the field.
    fireEvent.keyDown(field(), { key: 'Tab' });
    expect(field()).toHaveFocus();
    const escapes = vi.fn();
    window.addEventListener('keydown', escapes);
    fireEvent.keyDown(field(), { key: 'Escape' });
    window.removeEventListener('keydown', escapes);
    expect(palette()).toBeNull();
    // Escape listeners of the screen behind never see it.
    expect(escapes).not.toHaveBeenCalled();
    expect(find).toHaveFocus();
  });

  it('moves through the rows with the arrows, around the ends', async () => {
    backend(withInstances([SURVIVAL, CREATIVE]));
    await ready();
    rememberQuery('sodium');
    press({ ctrlKey: true });
    const options = screen.getAllByRole('option');
    // Two recent installations and a past query; the rail's screens are not repeated.
    expect(options).toHaveLength(3);
    const listbox = screen.getByRole('listbox', { name: 'Results' });
    expect(field()).toHaveAttribute('aria-controls', listbox.id);
    expect(field()).toHaveAttribute('aria-expanded', 'true');
    expect(
      within(listbox)
        .getAllByRole('group')
        .map((group) => group.getAttribute('aria-labelledby') ?? ''),
    ).toHaveLength(2);
    expect(screen.getByRole('group', { name: 'Recent' })).toBeVisible();
    expect(screen.getByRole('group', { name: 'Recent searches' })).toBeVisible();
    expect(screen.queryByRole('group', { name: 'Pages and actions' })).toBeNull();
    const active = () => field().getAttribute('aria-activedescendant');
    expect(active()).toBe(options[0]?.id);
    expect(options[0]).toHaveAttribute('aria-selected', 'true');
    expect(options[0]).toHaveAccessibleName('Survival Minecraft 1.21.1 · Not installed Install');
    fireEvent.keyDown(field(), { key: 'ArrowDown' });
    expect(active()).toBe(options[1]?.id);
    expect(options[1]).toHaveAttribute('aria-selected', 'true');
    expect(options[0]).toHaveAttribute('aria-selected', 'false');
    fireEvent.keyDown(field(), { key: 'ArrowUp' });
    fireEvent.keyDown(field(), { key: 'ArrowUp' });
    expect(active()).toBe(options[2]?.id);
    fireEvent.keyDown(field(), { key: 'ArrowDown' });
    expect(active()).toBe(options[0]?.id);
    expect(announced()).toHaveTextContent('3 results');
  });

  it('searches a past query again, and keeps what was chosen from a search', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('sett');
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(palette()).toBeNull();

    press({ ctrlKey: true });
    const past = screen.getByRole('option', { name: 'sett Search' });
    fireEvent.click(past);
    // The palette stays, searching it.
    expect(field()).toHaveValue('sett');
    expect(field()).toHaveFocus();
    const dialog = palette();
    if (dialog === null) throw new Error('The palette is closed.');
    expect(within(dialog).getAllByRole('option')[0]).toHaveAccessibleName('Settings Go');
  });

  it('shows the screens before anything is typed when nothing is recent', async () => {
    backend(withInstances([]));
    await ready();
    press({ ctrlKey: true });
    expect(screen.getByRole('group', { name: 'Pages and actions' })).toBeVisible();
    expect(screen.queryByRole('group', { name: 'Recent' })).toBeNull();
  });

  it('shows what a row does and its key on the chosen row only, without key caps', async () => {
    backend(withInstances([SURVIVAL, CREATIVE]));
    await ready();
    press({ ctrlKey: true });
    type('s');
    const [first, second] = screen.getAllByRole('option');
    if (first === undefined || second === undefined) throw new Error('no rows');
    expect(first.querySelector('[aria-hidden="true"] svg, svg')).not.toBeNull();
    expect(document.querySelector('kbd')).toBeNull();
    // The action is still read out on every row.
    expect(second).toHaveAccessibleName(/Go$|Install$|Play$|Open$|Create$/);
    expect(within(second).queryByText('Ctrl')).toBeNull();
  });

  it('opens a page with Enter, and highlights what matched', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('sett');
    const first = screen.getAllByRole('option')[0];
    expect(first).toHaveAccessibleName('Settings Go');
    expect(first?.querySelector('mark')).toHaveTextContent(/^Sett$/);
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(palette()).toBeNull();
    const nav = screen.getByRole('navigation', { name: 'Main' });
    expect(within(nav).getByRole('button', { name: 'Settings' })).toHaveAttribute(
      'aria-current',
      'page',
    );
  });

  it('opens the console, sections, and a new installation with a loader', async () => {
    const calls = backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('console');
    expect(screen.getAllByRole('option')[0]).toHaveAccessibleName('Open console Diagnostics Open');
    fireEvent.keyDown(field(), { key: 'Enter' });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'open_console')).toBe(true);
    });

    press({ ctrlKey: true });
    type('privacy');
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(await screen.findByRole('tab', { name: 'Privacy' })).toHaveAttribute(
      'aria-selected',
      'true',
    );

    press({ ctrlKey: true });
    type('with fabric');
    expect(screen.getAllByRole('option')[0]).toHaveAccessibleName(
      'New installation with Fabric Installations Create',
    );
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(await screen.findByRole('radio', { name: 'Fabric' })).toBeChecked();
  });

  it('chooses a row with a click, keeping focus in the field', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('mods');
    const mods = screen.getByRole('option', { name: 'Mods Go' });
    fireEvent.mouseMove(mods);
    expect(field()).toHaveAttribute('aria-activedescendant', mods.id);
    // The press itself does not move focus out of the field.
    expect(fireEvent.mouseDown(mods)).toBe(false);
    fireEvent.click(mods);
    expect(palette()).toBeNull();
    expect(
      within(screen.getByRole('navigation', { name: 'Main' })).getByRole('button', {
        name: 'Mods',
      }),
    ).toHaveAttribute('aria-current', 'page');
  });

  it('opens an installation with Enter, and runs its main action with Ctrl+Enter', async () => {
    const calls = backend(withInstances([SURVIVAL, CREATIVE]));
    await ready();
    press({ ctrlKey: true });
    type('surv');
    expect(screen.getAllByRole('option')[0]).toHaveAccessibleName(
      'Survival Minecraft 1.21.1 · Not installed Install',
    );
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    expect(palette()).toBeNull();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'install_instance')?.args).toMatchObject({
        request: { payload: { instanceId: SURVIVAL.id } },
      });
    });

    // Another installation is chosen first, then played in the launch bar.
    press({ ctrlKey: true });
    type('creat');
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'launch_game')?.args).toMatchObject({
        request: { payload: { instanceId: CREATIVE.id } },
      });
    });
    expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
      request: { payload: { selectedInstanceId: CREATIVE.id } },
    });
  });

  it('opens an installation with plain Enter, leaving a new-installation form', async () => {
    const calls = backend(withInstances([SURVIVAL, CREATIVE]));
    await ready();
    fireEvent.click(screen.getByRole('button', { name: /^New installation/ }));
    expect(screen.getByRole('heading', { name: 'New installation' })).toBeVisible();
    press({ ctrlKey: true });
    type('creat');
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(palette()).toBeNull();
    // The list with the installation asked for, not the form left open.
    expect(await screen.findByRole('heading', { level: 2, name: 'Installations' })).toBeVisible();
    expect(screen.queryByRole('heading', { name: 'New installation' })).toBeNull();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { selectedInstanceId: CREATIVE.id } },
      });
    });
    // Opening is not playing.
    expect(calls.some((c) => c.cmd === 'install_instance' || c.cmd === 'launch_game')).toBe(false);
  });

  it('keeps focus in the field when its frame is pressed, and gives it back from the scrim', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    const find = findButton();
    fireEvent.click(find);
    const dialog = palette();
    if (dialog === null) throw new Error('The palette is closed.');
    // A press on a group heading keeps the keys working in the field.
    expect(fireEvent.mouseDown(within(dialog).getByText('Recent'))).toBe(false);
    // The field itself takes presses as usual.
    expect(fireEvent.mouseDown(field())).toBe(true);
    // A press on the dimmed screen closes it, and the browser does not move focus after.
    const backdrop = dialog.parentElement;
    if (backdrop === null) throw new Error('The palette has no backdrop.');
    expect(fireEvent.mouseDown(backdrop)).toBe(false);
    expect(palette()).toBeNull();
    expect(find).toHaveFocus();
  });

  it('says when nothing is found', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('zzqx <b>');
    expect(
      await screen.findByText('Nothing found. Try a shorter word or another spelling.'),
    ).toBeVisible();
    expect(screen.queryAllByRole('option')).toHaveLength(0);
    expect(field()).toHaveAttribute('aria-expanded', 'false');
    expect(field()).not.toHaveAttribute('aria-activedescendant');
    expect(announced()).toHaveTextContent('Nothing found');
    // Typed markup stays text.
    expect(document.querySelector('b')).toBeNull();
  });

  it('asks the catalog after a pause and drops answers to older queries', async () => {
    const asked: { text: string; answer: (page: ModsSearchPage) => void }[] = [];
    const calls = backend(withInstances([SURVIVAL]), {
      search: (text) =>
        new Promise<ModsSearchPage>((resolve) => {
          asked.push({ text, answer: resolve });
        }),
    });
    await ready();
    press({ ctrlKey: true });
    vi.useFakeTimers();
    const searches = () => calls.filter((c) => c.cmd === 'mods_search');
    type('s');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    // One character never reaches the catalog.
    expect(searches()).toHaveLength(0);
    type('so');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    type('sod');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(249);
    });
    expect(searches()).toHaveLength(0);
    expect(screen.getByText('Searching the catalog…')).toBeVisible();
    // Heard too, so "Nothing found" is never said alone while the catalog is asked.
    expect(announced()).toHaveTextContent(/Searching the catalog…$/);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(searches()).toHaveLength(1);
    expect(searches()[0]?.args).toEqual({
      query: {
        text: 'sod',
        kind: 'mod',
        game: null,
        loader: null,
        category: null,
        sort: null,
        offset: 0,
        limit: 5,
        lang: null,
      },
    });

    type('sodium');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(250);
    });
    expect(searches()).toHaveLength(2);
    asked[1]?.answer({ total: 1, hits: [hit('p-2', 'Sodium Extra')] });
    await settle();
    asked[0]?.answer({ total: 1, hits: [hit('p-1', 'Sodalite')] });
    await settle();
    expect(screen.getByRole('option', { name: /^Sodium Extra In the catalog/ })).toBeVisible();
    expect(screen.queryByText('Sodalite')).toBeNull();
    expect(screen.getByRole('group', { name: 'Mods' })).toBeVisible();
  });

  it('opens a catalog hit on its page in Mods', async () => {
    const calls = backend(withInstances([SURVIVAL]), {
      search: () => ({ total: 1, hits: [hit('p-9', 'Fabric API')] }),
    });
    await ready();
    press({ ctrlKey: true });
    type('fabric api');
    const found = await screen.findByRole('option', { name: /^Fabric API In the catalog/ });
    fireEvent.click(found);
    expect(palette()).toBeNull();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mods_project')?.args).toEqual({
        project: 'p-9',
        lang: null,
      });
    });
  });

  it('opens a pasted page of the site without searching for its words', async () => {
    const calls = backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('https://fenek.to/ru/shader/complementary-reimagined');
    const row = screen.getByRole('option', { name: /^complementary-reimagined Page on/ });
    vi.useFakeTimers();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    vi.useRealTimers();
    expect(calls.some((c) => c.cmd === 'mods_search')).toBe(false);
    fireEvent.click(row);
    expect(palette()).toBeNull();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mods_project')?.args).toEqual({
        project: 'complementary-reimagined',
        lang: null,
      });
    });
  });

  it('opens a link from the site on its page, which takes no click for a moment', async () => {
    const calls = backend(withInstances([SURVIVAL]), {
      siteLink: { kind: 'world', slug: 'skyblock' },
    });
    await ready();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'mods_project')?.args).toEqual({
        project: 'skyblock',
        lang: null,
      });
    });
    expect(document.querySelector('[inert]')).not.toBeNull();
    await waitFor(
      () => {
        expect(document.querySelector('[inert]')).toBeNull();
      },
      { timeout: 2000 },
    );
  });

  it('offers projects sent from the website, which open on their page', async () => {
    const calls = backend(withInstances([SURVIVAL]));
    await ready();
    await act(async () => {
      await emit('friends://site-links', [
        { kind: 'mod', slug: 'one' },
        { kind: 'map', slug: 'junk' },
        { kind: 'mod', slug: '../x' },
        'fenek://mod/x',
        { kind: 'shader', slug: 'two' },
        { kind: 'mod', slug: 'three' },
        { kind: 'world', slug: 'four' },
      ]);
    });
    const cards = screen.getByRole('region', { name: 'Projects from the site' });
    // The newest three, junk left out.
    expect(within(cards).queryByText('one')).toBeNull();
    expect(within(cards).queryByText('junk')).toBeNull();
    expect(within(cards).getByText('two')).toBeVisible();
    expect(within(cards).getByText('three')).toBeVisible();
    fireEvent.click(within(cards).getAllByRole('button', { name: 'Dismiss' }).at(1) as HTMLElement);
    expect(within(cards).queryByText('three')).toBeNull();
    fireEvent.click(within(cards).getAllByRole('button', { name: 'Open' }).at(1) as HTMLElement);
    await waitFor(() => {
      expect(
        calls
          .filter((c) => c.cmd === 'mods_project')
          .map((c) => (c.args as { project: string }).project),
      ).toContain('four');
    });
    expect(screen.getByRole('region', { name: 'Projects from the site' })).toBeVisible();
    expect(screen.queryByText('four')).toBeNull();
  });

  it('opens the shot the game sent to a friend in Screenshots, with its friends window', async () => {
    const file = '2026-11-08_06.40.12.png';
    const options: Options = {
      gallery: {
        installations: [
          {
            instanceId: SURVIVAL.id,
            screenshots: [
              { file, takenAt: '2026-11-08T06:40:12Z', bytes: 10, width: 10, height: 10 },
            ],
          },
        ],
        totalBytes: 10,
      },
    };
    const calls = backend(withInstances([SURVIVAL]), options);
    await ready();
    expect(screen.queryByRole('dialog', { name: 'Send screenshot' })).toBeNull();
    options.gameShot = { instanceId: SURVIVAL.id, file };
    await act(async () => {
      await emit('gallery://to-friend', null);
    });
    const panel = await screen.findByRole('dialog', { name: 'Send screenshot' });
    expect(within(panel).getByText(file)).toBeVisible();
    expect(calls.some((c) => c.cmd === 'shot_send')).toBe(false);
  });

  it('opens Worlds when "Invite friends" was pressed in the game', async () => {
    const options: Options = {};
    const calls = backend(withInstances([SURVIVAL]), options);
    await ready();
    options.gameInvite = true;
    await act(async () => {
      await emit('worlds://invite', null);
    });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'worlds_state')).toBe(true);
    });
    expect(options.gameInvite).toBeUndefined();
    // Nothing opens to friends by itself.
    expect(calls.some((c) => c.cmd === 'worlds_solo_open')).toBe(false);
  });

  it('ignores junk from the core in place of a link', async () => {
    const calls = backend(withInstances([SURVIVAL]), {
      siteLink: { kind: 'mod', slug: '../../etc/passwd' },
    });
    await ready();
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'site_link_take')).toBe(true);
    });
    expect(calls.some((c) => c.cmd === 'mods_project')).toBe(false);
    expect(screen.getByRole('region', { name: 'Launch' })).toBeVisible();
  });

  it('never asks the catalog offline, and says so', async () => {
    const calls = backend(withInstances([SURVIVAL], { network: 'offline' }));
    await ready();
    press({ ctrlKey: true });
    vi.useFakeTimers();
    type('sodium');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(calls.some((c) => c.cmd === 'mods_search')).toBe(false);
    expect(
      screen.getByText('Catalog search will work again when you’re back online.'),
    ).toBeVisible();
    expect(announced()).toHaveTextContent(
      'Catalog search will work again when you’re back online.',
    );
  });

  it('reads installed mods only of installations with a mod loader', async () => {
    const fabric = instanceFixture({
      id: 'a1a1a1a1-0000-4000-8000-000000000001',
      displayName: 'Fabric world',
      loader: { kind: 'fabric', version: '0.16.9' },
    });
    const forge = instanceFixture({
      id: 'a1a1a1a1-0000-4000-8000-000000000002',
      displayName: 'Forge world',
      loader: { kind: 'forge', version: '1.21.1-52.0.1' },
    });
    const optifine = instanceFixture({
      id: 'a1a1a1a1-0000-4000-8000-000000000003',
      displayName: 'OptiFine world',
      loader: { kind: 'optifine', version: '1.21.1_HD_U_J1' },
    });
    const calls = backend(withInstances([SURVIVAL, fabric, forge, optifine]), {
      content: {
        [fabric.id]: [
          item({}),
          item({ path: 'shaderpacks/x.zip', folder: 'shaderpacks', title: 'Sodium shaders' }),
        ],
      },
    });
    await ready();
    press({ ctrlKey: true });
    await waitFor(() => {
      expect(
        calls
          .filter((c) => c.cmd === 'mods_content')
          .map((c) => (c.args as { instanceId: string }).instanceId)
          .sort(),
      ).toEqual([fabric.id, forge.id]);
    });
    type('sodi');
    const sodium = await screen.findByRole('option', {
      name: 'Sodium Installed in “Fabric world” On',
    });
    expect(screen.queryByText('Sodium shaders')).toBeNull();
    fireEvent.click(sodium);
    expect(await screen.findByRole('tab', { name: 'Installed' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.getByLabelText('Installation')).toHaveValue(fabric.id);
  });

  it('ignores the Enter that ends an IME composition', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('sett');
    // A still clock: a slow machine must not stretch the moment after the composition.
    const clock = vi.spyOn(Date, 'now').mockReturnValue(Date.now());
    fireEvent.keyDown(field(), { key: 'Enter', isComposing: true });
    expect(palette()).toBeVisible();
    // WebKit sends the Enter after the composition has ended.
    fireEvent.compositionEnd(field());
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(palette()).toBeVisible();
    fireEvent.keyUp(field(), { key: 'Enter' });
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(palette()).toBeNull();
    clock.mockRestore();
  });

  it('takes an Enter after a candidate picked with the mouse', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('sett');
    const now = Date.now();
    const clock = vi.spyOn(Date, 'now').mockReturnValue(now);
    fireEvent.compositionEnd(field());
    // No key was released; a moment later the Enter is the player's own.
    clock.mockReturnValue(now + 1000);
    fireEvent.keyDown(field(), { key: 'Enter' });
    expect(palette()).toBeNull();
  });

  it('reads right to left, keeping the keys left to right', async () => {
    backend(withInstances([SURVIVAL], {}, { language: 'ar' }));
    render(<App />);
    const find = await screen.findByRole('button', { name: 'بحث' }, { timeout: 5000 });
    fireEvent.click(find);
    const dialog = screen.getByRole('dialog', { name: 'البحث في المشغّل' });
    const input = within(dialog).getByRole('combobox');
    expect(input).toHaveAttribute('placeholder', 'تثبيت أو تعديل أو إعداد');
    expect(input).toHaveAttribute('dir', 'auto');
    expect(within(dialog).getByRole('group', { name: 'الأخيرة' })).toBeVisible();
    for (const key of within(dialog).getAllByText('Ctrl')) {
      expect(key.closest('[dir]')).toHaveAttribute('dir', 'ltr');
    }
  });
});

describe('CommandPalette actions in a row', () => {
  afterEach(() => {
    vi.useRealTimers();
    forgetRecentQueries();
    forgetReleases();
  });

  const FABRIC = instanceFixture({
    id: 'b2b2b2b2-0000-4000-8000-000000000001',
    displayName: 'Fabric world',
    loader: { kind: 'fabric', version: '0.16.9' },
  });

  const SODIUM_VERSION: ModsVersion = {
    id: 'v-sodium',
    projectId: 'p-sodium',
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
  };

  function args(calls: { cmd: string; args: unknown }[], cmd: string) {
    return calls.filter((c) => c.cmd === cmd).map((c) => c.args);
  }

  it('turns an installed mod off with Ctrl+Enter, staying open', async () => {
    const calls = backend(withInstances([FABRIC]), {
      content: { [FABRIC.id]: [item({})] },
    });
    await ready();
    press({ ctrlKey: true });
    type('sodi');
    await screen.findByRole('option', { name: 'Sodium Installed in “Fabric world” On' });
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    await screen.findByRole('option', { name: 'Sodium Installed in “Fabric world” Off' });
    expect(args(calls, 'mods_needed_by')).toEqual([
      { instanceId: FABRIC.id, path: 'mods/sodium.jar' },
    ]);
    expect(
      args(calls, 'mods_set_enabled').map(
        (a) => (a as { request: MutationRequest<unknown> }).request.payload,
      ),
    ).toEqual([{ instanceId: FABRIC.id, path: 'mods/sodium.jar', enabled: false }]);
    expect(palette()).toBeVisible();
    expect(announced()).toHaveTextContent('Off');
  });

  it('leaves a mod other mods need on, and says which', async () => {
    const calls = backend(withInstances([FABRIC]), {
      content: { [FABRIC.id]: [item({})] },
      neededBy: ['Iris'],
    });
    await ready();
    press({ ctrlKey: true });
    type('sodi');
    await screen.findByRole('option', { name: /^Sodium/ });
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    await screen.findByRole('option', { name: 'Sodium Needed by Iris On' });
    expect(args(calls, 'mods_set_enabled')).toEqual([]);
  });

  it('turns a mod on with its switch, without opening it', async () => {
    const calls = backend(withInstances([FABRIC]), {
      content: { [FABRIC.id]: [item({ enabled: false, path: 'mods/sodium.jar.disabled' })] },
    });
    await ready();
    press({ ctrlKey: true });
    type('sodi');
    const row = await screen.findByRole('option', { name: /Off$/ });
    const toggle = row.querySelector('[aria-hidden="true"][class*="toggle"]');
    if (toggle === null) throw new Error('No switch.');
    fireEvent.mouseDown(toggle);
    fireEvent.click(toggle);
    await screen.findByRole('option', { name: /On$/ });
    expect(palette()).toBeVisible();
    expect(field()).toHaveFocus();
    expect(args(calls, 'mods_needed_by')).toEqual([]);
  });

  it('adds a catalog mod to the chosen installation with Ctrl+Enter', async () => {
    const calls = backend(withInstances([FABRIC]), {
      search: () => ({ total: 1, hits: [hit('p-sodium', 'Sodium')] }),
      versions: [SODIUM_VERSION],
    });
    await ready();
    press({ ctrlKey: true });
    type('sodium');
    const row = await screen.findByRole('option', {
      name: 'Sodium In the catalog · 1.2K downloads Add to Fabric world',
    });
    expect(within(row).getByText('Ctrl')).toBeInTheDocument();
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    await screen.findByRole('option', { name: /^Sodium In the catalog.* Added$/ });
    const payload = { instanceId: FABRIC.id, version: 'v-sodium', world: null, replaces: null };
    expect(args(calls, 'mods_plan')).toEqual([{ payload }]);
    expect(
      args(calls, 'mods_enqueue_content').map(
        (a) => (a as { request: MutationRequest<unknown> }).request.payload,
      ),
    ).toEqual([
      { instanceId: FABRIC.id, title: 'Sodium', work: { kind: 'mods', version: 'v-sodium' } },
    ]);
    expect(palette()).toBeVisible();
  });

  it('opens the mod page when something stands in the way of adding it', async () => {
    const calls = backend(withInstances([FABRIC]), {
      search: () => ({ total: 1, hits: [hit('p-sodium', 'Sodium')] }),
      versions: [SODIUM_VERSION],
      plan: { missing: [{ projectId: 'p-x', title: 'X' }] },
    });
    await ready();
    press({ ctrlKey: true });
    type('sodium');
    await screen.findByRole('option', { name: /Add to Fabric world$/ });
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    await waitFor(() => {
      expect(palette()).toBeNull();
    });
    await waitFor(() => {
      expect(args(calls, 'mods_project')).toEqual([{ project: 'p-sodium', lang: null }]);
    });
    expect(args(calls, 'mods_enqueue_content')).toEqual([]);
  });

  it('offers no adding when the chosen installation runs no mods', async () => {
    backend(withInstances([SURVIVAL]), {
      search: () => ({ total: 1, hits: [hit('p-sodium', 'Sodium')] }),
    });
    await ready();
    press({ ctrlKey: true });
    type('sodium');
    await screen.findByRole('option', { name: 'Sodium In the catalog · 1.2K downloads Mod page' });
  });

  it('shows the memory the launcher chooses as Auto until the scale moves', async () => {
    const calls = backend(withInstances([{ ...SURVIVAL, memoryAuto: true }]));
    await ready();
    press({ ctrlKey: true });
    type('memory');
    await screen.findByRole('option', { name: 'Memory Survival Auto' });
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    const scale = screen.getByRole('slider', { name: 'Memory Survival' });
    expect(scale).toHaveAttribute('aria-valuetext', 'Auto');
    fireEvent.change(scale, { target: { value: '6144' } });
    expect(screen.getByRole('option', { name: 'Memory Survival 6 GiB' })).toBeVisible();
    await waitFor(() => {
      expect(
        args(calls, 'update_instance_settings').map(
          (a) => (a as { request: MutationRequest<unknown> }).request.payload,
        ),
      ).toEqual([
        {
          instanceId: SURVIVAL.id,
          maxHeapMib: 6144,
          memoryAuto: false,
          resolution: SURVIVAL.resolution,
        },
      ]);
    });
  });

  it('sets the memory on a scale in the row, saved once it rests', async () => {
    const calls = backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    type('memory');
    await screen.findByRole('option', { name: 'Memory Survival 4 GiB' });
    fireEvent.keyDown(field(), { key: 'Enter', ctrlKey: true });
    const scale = screen.getByRole('slider', { name: 'Memory Survival' });
    expect(scale).toHaveFocus();
    expect(scale).toHaveAttribute('aria-valuetext', '4 GiB');
    fireEvent.change(scale, { target: { value: '6144' } });
    expect(screen.getByRole('option', { name: 'Memory Survival 6 GiB' })).toBeVisible();
    await waitFor(() => {
      expect(
        args(calls, 'update_instance_settings').map(
          (a) => (a as { request: MutationRequest<unknown> }).request.payload,
        ),
      ).toEqual([
        {
          instanceId: SURVIVAL.id,
          maxHeapMib: 6144,
          memoryAuto: false,
          resolution: SURVIVAL.resolution,
        },
      ]);
    });
    // Escape gives the keys back to the field; the palette stays.
    fireEvent.keyDown(scale, { key: 'Escape' });
    expect(field()).toHaveFocus();
    expect(palette()).toBeVisible();
  });

  it('keeps the memory scale out of what is shown before anything is typed', async () => {
    backend(withInstances([SURVIVAL]));
    await ready();
    press({ ctrlKey: true });
    expect(screen.queryByRole('slider')).toBeNull();
  });
});
