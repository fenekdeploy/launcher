import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type {
  AppSnapshot,
  InstanceSummary,
  ModsHit,
  RunSummary,
  ServerAd,
  UserData,
} from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { forgetMoods } from './moods/useMoods';
import { InstancesView } from './InstancesView';

const nothingInside: UserData = {
  worlds: [],
  mods: 0,
  resourcePacks: 0,
  shaderPacks: 0,
  screenshots: 0,
  bytes: 0,
};

function backend() {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'set_app_settings') return snapshotFixture().settings;
    if (cmd === 'repair_instance') return { operationId: 'op-1' };
    if (cmd === 'inspect_instance') return nothingInside;
    return null;
  });
  return calls;
}

/** Presses an entry of the installation's ⋯ menu. */
function fromMenu(name: string | RegExp) {
  fireEvent.click(screen.getByRole('button', { name: 'Installation actions' }));
  fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name }));
}

function instance(n: number, overrides: Partial<InstanceSummary> = {}): InstanceSummary {
  return instanceFixture({
    id: `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`,
    displayName: `Install ${String(n)}`,
    createdAt: `2026-10-${String(n).padStart(2, '0')}T12:00:00Z`,
    ...overrides,
  });
}

function snapshot(instances: InstanceSummary[], overrides: Partial<AppSnapshot> = {}) {
  const base = snapshotFixture();
  return snapshotFixture({
    instances,
    ...overrides,
    settings: {
      ...base.settings,
      selectedInstanceId: instances[0]?.id ?? null,
      ...overrides.settings,
    },
  });
}

const versions = {
  versions: [
    { id: '26.4-snapshot-1', versionType: 'snapshot' },
    { id: '26.3', versionType: 'release' },
    { id: '1.21.1', versionType: 'release' },
    { id: '1.21.1-pre1', versionType: 'snapshot' },
  ].map((v) => ({ ...v, releaseTime: null, availability: 'available' })),
  fetchedAt: null,
  stale: false,
  error: null,
  latestRelease: '26.3',
  latestSnapshot: '26.4-snapshot-1',
};

function ad(id: string): ServerAd {
  return {
    id,
    name: `Server ${id}`,
    address: `play${id}.example.net`,
    text: 'Survival with clans.',
    version: '1.21.4',
    versions: ['1.21.4'],
    icon: null,
    up: true,
    online: 12,
    max: 100,
    startsAt: null,
    endsAt: Math.floor(Date.now() / 1000) + 3600,
    weight: 10,
    erid: null,
    banner: null,
    licensed: null,
    tags: ['survival'],
    vetted: false,
  };
}

/** A modpack in the catalog's list. */
function pack(id: string, title: string): ModsHit {
  return {
    id,
    kind: 'modpack',
    slug: id,
    title,
    summary: 'A pack.',
    icon: null,
    downloads: 1200,
    status: 'ready',
    updated: 0,
    author: null,
    sources: [],
    loaders: ['fabric'],
    categoryIds: [],
    cover: null,
  };
}

/** The core for the screen shown with no installation. */
function startBackend({ ads = [] as ServerAd[], packs = [] as ModsHit[] } = {}) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'list_supported_versions':
        return versions;
      case 'feed_server_ads':
        return { ads, stale: false };
      case 'mods_search':
        return { total: packs.length, hits: packs };
      case 'create_instance':
        return instance(1, { displayName: 'Minecraft 26.3', versionId: '26.3' });
      case 'set_instance_icon':
        return instance(1);
      case 'set_app_settings':
        return snapshotFixture().settings;
      case 'install_instance':
        return { operationId: 'op-1' };
      default:
        return null;
    }
  });
  return calls;
}

/** The rows' names, in the order shown. */
/** The installations' rows, without the new-installation row at the list's end. */
function rows(): HTMLElement[] {
  return within(screen.getByRole('list', { name: 'Installations' }))
    .getAllByRole('button')
    .filter((row) => !row.textContent.startsWith('New installation'));
}

function rowNames(): string[] {
  return rows().map((row) => row.querySelector('span > span')?.textContent ?? '');
}

const many = [
  instance(1, { displayName: 'Survival', versionId: '1.21.1' }),
  instance(2, {
    displayName: 'Shaders',
    versionId: '1.21.1',
    loader: { kind: 'fabric', version: '0.16.9' },
    lastPlayedAt: '2026-10-20T19:12:00Z',
  }),
  instance(3, { displayName: 'Old server', versionId: '1.12.2' }),
  instance(4, { displayName: 'Creative', versionId: '26.3' }),
  instance(5, { displayName: 'Snapshot', versionId: '26.4-snapshot-3' }),
  instance(6, { displayName: 'Hardcore', versionId: '1.20.1' }),
  instance(7, {
    displayName: 'Skyblock',
    versionId: '1.16.5',
    lastPlayedAt: '2026-10-21T10:00:00Z',
  }),
];

describe('InstancesView', () => {
  it('shows search and order only for more than six installations', () => {
    backend();
    const { rerender } = render(<InstancesView snapshot={snapshot(many.slice(0, 6))} />);
    expect(screen.getByRole('heading', { level: 2, name: 'Installations' })).toBeVisible();
    expect(screen.getByText('6 installations')).toBeInTheDocument();
    expect(screen.queryByRole('searchbox')).toBeNull();
    expect(screen.queryByRole('group', { name: 'Sort by' })).toBeNull();
    rerender(<InstancesView snapshot={snapshot(many)} />);
    const search = screen.getByRole('searchbox', { name: 'Find in the list' });
    expect(search).toHaveAttribute('maxLength', '64');
    expect(screen.getByRole('group', { name: 'Sort by' })).toBeVisible();
    // The search is not a "Name" field (the rename and create forms own that label).
    expect(screen.queryByLabelText('Name')).toBeNull();
  });

  it('marks an installation whose modpack has a newer version', async () => {
    const first = instance(1);
    const second = instance(2);
    mockIPC((cmd) => {
      if (cmd === 'feed_mod_updates')
        return [
          { instanceId: first.id, foundAt: 1, updates: [], pack: null, keptAt: null },
          {
            instanceId: second.id,
            foundAt: 1,
            updates: [],
            pack: {
              projectId: 'room',
              title: 'Friends',
              icon: null,
              fromNumber: '',
              toVersionId: 'v2',
              toNumber: '',
              code: 'K7QM-3XRP',
            },
            keptAt: null,
          },
        ];
      return null;
    });
    render(<InstancesView snapshot={snapshot([first, second])} />);
    const row = await screen.findByRole('button', { name: /Install 2.*pack update/ });
    expect(row).toBeVisible();
    expect(screen.queryByRole('button', { name: /Install 1.*modpack update/ })).toBeNull();
  });

  it('finds and orders the installations, keeping the chosen one in the panel', () => {
    backend();
    render(<InstancesView snapshot={snapshot(many)} />);
    // Recent first: the last game, then the newest installation.
    expect(rowNames()).toEqual([
      'Skyblock',
      'Shaders',
      'Hardcore',
      'Snapshot',
      'Creative',
      'Old server',
      'Survival',
    ]);
    expect(screen.getByRole('button', { name: 'Recent' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Name' }));
    expect(screen.getByRole('button', { name: 'Name' })).toHaveAttribute('aria-pressed', 'true');
    expect(rowNames()).toEqual([
      'Creative',
      'Hardcore',
      'Old server',
      'Shaders',
      'Skyblock',
      'Snapshot',
      'Survival',
    ]);
    fireEvent.click(screen.getByRole('button', { name: 'Version' }));
    expect(rowNames()).toEqual([
      'Snapshot',
      'Creative',
      'Shaders',
      'Survival',
      'Hardcore',
      'Skyblock',
      'Old server',
    ]);

    const search = screen.getByRole('searchbox', { name: 'Find in the list' });
    fireEvent.change(search, { target: { value: '  FABRIC ' } });
    expect(rowNames()).toEqual(['Shaders']);
    // Survival is still the chosen one, though the search hides its row.
    expect(screen.getByRole('heading', { level: 3, name: 'Survival' })).toBeVisible();
    fireEvent.change(search, { target: { value: '<img src=x onerror=alert(1)>' } });
    expect(screen.queryByRole('list', { name: 'Installations' })).toBeNull();
    expect(screen.getByText('Nothing found.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    expect(search).toHaveValue('');
    expect(rowNames()).toHaveLength(many.length);
  });

  it('chooses an installation through the settings', async () => {
    const calls = backend();
    render(<InstancesView snapshot={snapshot(many.slice(0, 3))} />);
    const row = screen.getByRole('button', { name: /^Old server/ });
    expect(row).not.toHaveAttribute('aria-current');
    expect(within(row).getByText('Minecraft 1.12.2')).toBeVisible();
    expect(screen.getByRole('button', { name: /^Survival/ })).toHaveAttribute(
      'aria-current',
      'true',
    );
    fireEvent.click(row);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { selectedInstanceId: many[2]?.id } },
      });
    });
  });

  it('keeps finding usable while the settings are read-only', () => {
    const calls = backend();
    const base = snapshotFixture().settings;
    render(
      <InstancesView
        snapshot={snapshot(many, {
          settings: { ...base, selectedInstanceId: many[0]?.id ?? null, writable: false },
        })}
      />,
    );
    for (const row of rows()) {
      expect(row).toBeDisabled();
    }
    expect(screen.getByRole('button', { name: 'Import from another launcher' })).toBeDisabled();
    expect(screen.getByRole('button', { name: /^New installation/ })).toBeEnabled();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Find in the list' }), {
      target: { value: 'sky' },
    });
    expect(rowNames()).toEqual(['Skyblock']);
    fireEvent.click(screen.getByRole('button', { name: 'Name' }));
    expect(screen.getByRole('button', { name: 'Name' })).toHaveAttribute('aria-pressed', 'true');
    expect(calls.some((c) => c.cmd === 'set_app_settings')).toBe(false);
  });

  it('reaches Rename, Duplicate and Delete through the installation menu', async () => {
    const calls = backend();
    render(<InstancesView snapshot={snapshot(many.slice(0, 2))} />);
    const menuButton = screen.getByRole('button', { name: 'Installation actions' });
    // The menu's name leaves the installation out, so a search for it finds the row only.
    expect(screen.getAllByRole('button', { name: /Survival/ })).toHaveLength(1);
    expect(menuButton).toHaveAttribute('title', 'Installation actions');
    fireEvent.click(menuButton);
    const menu = screen.getByRole('menu');
    expect(
      within(menu)
        .getAllByRole('menuitem')
        .map((item) => item.textContent),
    ).toEqual([
      // The installation's own tools come first.
      'Game folder',
      'Worlds folder',
      'Resource packs folder',
      'Logs folder',
      'Backups',
      'Add a note',
      'Rename',
      'Duplicate',
      'Export as a server',
      'Send to phone',
      'Delete installation',
    ]);
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Rename' }));
    expect(screen.getByLabelText('Name')).toHaveValue('Survival');
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByLabelText('Name')).toBeNull();
    expect(screen.getByRole('heading', { level: 3, name: 'Survival' })).toHaveFocus();

    fireEvent.click(menuButton);
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete installation' }));
    expect(await screen.findByText('Delete "Survival"?')).toBeVisible();
    expect(calls.some((c) => c.cmd === 'inspect_instance')).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByText('Delete "Survival"?')).toBeNull();
    fireEvent.click(menuButton);
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete installation' }));
    // Nothing of the player's inside: one plain Delete, no backup offer.
    expect(await screen.findByText('Delete "Survival"?')).toBeVisible();
    // Delete comes once the folder is read, which may take a moment.
    const remove = await screen.findByRole('button', { name: 'Delete installation' });
    expect(screen.queryByRole('button', { name: 'Back up and delete' })).toBeNull();
    fireEvent.click(remove);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'delete_instance')?.args).toMatchObject({
        request: { payload: { instanceId: many[0]?.id, backup: false } },
      });
    });
    expect(await screen.findByText('"Survival" was deleted.')).toBeVisible();
  });

  it('makes a shortcut that starts the installation from its menu', async () => {
    const calls: { cmd: string; args: unknown }[] = [];
    let fails = false;
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'get_app_info') return { os: 'windows' };
      if (cmd === 'instance_shortcut') {
        if (fails) throw new Error('no');
        return 'Survival.url';
      }
      return null;
    });
    render(<InstancesView snapshot={snapshot(many.slice(0, 2))} />);
    const menuButton = screen.getByRole('button', { name: 'Installation actions' });
    fireEvent.click(menuButton);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Start menu shortcut' }));
    expect(
      await screen.findByText(
        'The "Survival.url" shortcut is ready. It launches the game directly.',
      ),
    ).toBeVisible();
    expect(calls.find((c) => c.cmd === 'instance_shortcut')?.args).toEqual({
      instanceId: many[0]?.id,
      place: 'menu',
    });
    fails = true;
    fireEvent.click(menuButton);
    fireEvent.click(screen.getByRole('menuitem', { name: 'Desktop shortcut' }));
    expect(await screen.findByText('Couldn’t create the shortcut.')).toBeVisible();
  });

  it('reaches settings and content from the toolbar, the folder, backups and Verify from the menu', async () => {
    const calls = backend();
    const onOpenContent = vi.fn();
    const onOpenBackups = vi.fn();
    const ready = instance(1, { displayName: 'Survival', health: 'ready' });
    render(
      <InstancesView
        snapshot={snapshot([ready])}
        onOpenContent={onOpenContent}
        onOpenBackups={onOpenBackups}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Mods and content' }));
    expect(onOpenContent).toHaveBeenCalledWith(ready.id);
    fromMenu('Backups');
    expect(onOpenBackups).toHaveBeenCalledOnce();
    fromMenu('Game folder');
    fromMenu(/^Verify files/);
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'repair_instance')).toBeDefined();
    });
    expect(calls.find((c) => c.cmd === 'open_instance_folder')?.args).toMatchObject({
      request: { payload: { instanceId: ready.id, folder: null } },
    });
  });

  it('tells about the last game only when the data is about that game', () => {
    backend();
    const played = instance(1, {
      displayName: 'Survival',
      health: 'ready',
      lastPlayedAt: '2026-10-20T19:12:00Z',
      lastResult: { kind: 'launch', outcome: 'succeeded', finishedAt: '2026-10-20T19:54:00Z' },
    });
    const run: RunSummary = {
      runId: 'run-1',
      kind: 'game',
      instanceId: played.id,
      state: 'exited',
      startedAt: '2026-10-20T19:11:58Z',
      endedAt: '2026-10-20T19:54:00Z',
      exitCode: 0,
      durationMs: 42 * 60_000,
      drainTimedOut: false,
      outputTail: [],
      outputLinesDropped: 0,
      error: null,
      loggingDegraded: false,
      signal: null,
      diagnosis: null,
      server: null,
    };
    const { rerender } = render(
      <InstancesView snapshot={snapshot([instance(1, { displayName: 'Survival' })])} />,
    );
    expect(screen.queryByText(/Last played/)).toBeNull();

    rerender(<InstancesView snapshot={snapshot([played], { lastRun: run })} />);
    expect(
      screen.getByText(/^· Last played .+, 42 minutes\. The game ended without errors\.$/),
    ).toBeVisible();

    // Without this session's run there is no length, only the start and the ending.
    rerender(<InstancesView snapshot={snapshot([played])} />);
    expect(screen.getByText(/^· Last played .+\. The game ended without errors\.$/)).toBeVisible();
    expect(screen.queryByText(/minutes/)).toBeNull();

    // A repair since then replaced the result: the date moves to the details.
    const repaired = {
      ...played,
      lastResult: {
        kind: 'repair' as const,
        outcome: 'succeeded' as const,
        finishedAt: '2026-10-21T09:00:00Z',
      },
    };
    rerender(<InstancesView snapshot={snapshot([repaired])} />);
    expect(screen.queryByText(/^· Last played .+\./)).toBeNull();
    expect(screen.getByText('Last played')).toBeVisible();
    expect(screen.getByText('Last result')).toBeVisible();

    // The game runs again: the result is the previous game's.
    const running = { ...played, lastPlayedAt: '2026-10-22T08:00:00Z' };
    rerender(<InstancesView snapshot={snapshot([running])} />);
    expect(screen.queryByText(/^· Last played .+\./)).toBeNull();
    expect(screen.getByText('Last played')).toBeVisible();
  });

  it('shows only the new-installation form while creating', () => {
    backend();
    render(
      <InstancesView snapshot={snapshot(many)} createRequest={{ version: null, loader: null }} />,
    );
    expect(screen.queryByRole('heading', { name: 'Installations' })).toBeNull();
    expect(screen.queryByRole('button', { name: /^New installation/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /^Survival/ })).toBeNull();
    expect(screen.queryByRole('heading', { level: 3, name: 'Survival' })).toBeNull();
  });

  it('opens on bringing an installation in when asked from elsewhere', () => {
    backend();
    render(
      <InstancesView
        snapshot={snapshot(many)}
        createRequest={{ version: null, loader: null, bringIn: true }}
      />,
    );
    expect(screen.getByRole('dialog', { name: 'Import an installation' })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Installations' })).toBeVisible();
  });

  it("opens on the chosen installation's settings when a help guide's link asks", () => {
    backend();
    render(<InstancesView snapshot={snapshot(many)} settingsAsked />);
    expect(screen.getByRole('heading', { level: 3, name: 'Installation settings' })).toBeVisible();
  });

  it('brings focus back to New installation when the form closes', () => {
    backend();
    render(<InstancesView snapshot={snapshot(many)} />);
    fireEvent.click(screen.getByRole('button', { name: /^New installation/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Back to installations' }));
    expect(screen.getByRole('button', { name: /^New installation/ })).toHaveFocus();
  });

  it('offers one more installation as the last row of the list', () => {
    backend();
    render(<InstancesView snapshot={snapshot(many)} />);
    const list = screen.getByRole('list', { name: 'Installations' });
    const last = within(list).getAllByRole('button').at(-1);
    expect(last).toHaveAccessibleName(/^New installation\s*Any version/);
    fireEvent.click(last as HTMLElement);
    expect(screen.getByRole('heading', { level: 2, name: 'New installation' })).toBeVisible();
  });

  it('makes the first installation right on the screen when there is none', async () => {
    const calls = startBackend();
    render(<InstancesView snapshot={snapshot([])} />);
    expect(
      screen.getByRole('heading', { level: 2, name: 'What do you want to play?' }),
    ).toBeVisible();
    expect(screen.queryByRole('list', { name: 'Installations' })).toBeNull();
    const version = await screen.findByRole('combobox', { name: 'Version' });
    await waitFor(() => {
      expect(version).toHaveValue('26.3');
    });
    expect(within(version).getByRole('option', { name: '26.3 · release' })).toBeVisible();
    expect(
      within(version).getByRole('option', { name: '26.4-snapshot-1 · snapshot' }),
    ).toBeVisible();
    expect(screen.getByLabelText('Name')).toHaveValue('26.3');
    // Nine pictures at once, and all the others a press away.
    const pictures = screen.getByRole('radiogroup', { name: 'Picture' });
    expect(within(pictures).getAllByRole('radio')).toHaveLength(9);
    fireEvent.click(screen.getByRole('button', { name: 'All pictures' }));
    const dialog = screen.getByRole('dialog', { name: 'Choose a picture' });
    const cake = within(dialog).getByRole('button', { name: 'Cake' });
    fireEvent.click(cake);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(within(pictures).getAllByRole('radio')).toHaveLength(9);
    expect(within(pictures).getByRole('radio', { name: 'Cake' })).toBeChecked();

    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));
    await waitFor(() => {
      expect(calls.map((c) => c.cmd)).toContain('install_instance');
    });
    const order = calls
      .map((c) => c.cmd)
      .filter((cmd) =>
        ['create_instance', 'set_instance_icon', 'set_app_settings', 'install_instance'].includes(
          cmd,
        ),
      );
    expect(order).toEqual([
      'create_instance',
      'set_instance_icon',
      'set_app_settings',
      'install_instance',
    ]);
    expect(calls.find((c) => c.cmd === 'create_instance')?.args).toMatchObject({
      request: { payload: { displayName: '26.3', versionId: '26.3', loader: null } },
    });
    expect(calls.find((c) => c.cmd === 'set_instance_icon')?.args).toMatchObject({
      request: { payload: { icon: { kind: 'art', key: 'cake' } } },
    });
  });

  it('offers the latest release, modpacks and servers when there is no installation', async () => {
    const calls = startBackend({
      ads: [ad('1'), ad('2'), ad('3'), ad('4'), ad('5')],
      packs: [pack('p1', 'Better MC'), pack('p2', 'Create: Above'), pack('p3', 'Prominence')],
    });
    const play = vi.fn();
    const packs = vi.fn();
    render(
      <InstancesView
        snapshot={snapshot([])}
        quickPlay={{ play, pending: false, error: null }}
        onOpenPacks={packs}
      />,
    );
    expect(await screen.findByRole('heading', { name: 'Minecraft 26.3' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Play' }));
    expect(play).toHaveBeenCalledWith('26.3');
    const popular = await screen.findByRole('region', { name: 'Popular modpacks' });
    fireEvent.click(within(popular).getByRole('button', { name: /^Create: Above/ }));
    expect(packs).toHaveBeenLastCalledWith('p2');
    fireEvent.click(within(popular).getByRole('button', { name: 'All modpacks' }));
    expect(packs).toHaveBeenLastCalledWith();
    expect(calls.find((c) => c.cmd === 'mods_search')?.args).toMatchObject({
      query: { kind: 'modpack', sort: 'downloads', limit: 3 },
    });
    const servers = await screen.findByRole('region', { name: 'Or straight to a server' });
    expect(within(servers).getAllByRole('article')).toHaveLength(4);
    expect(calls.find((c) => c.cmd === 'feed_server_ads')?.args).toEqual({
      place: 'installs',
      refresh: false,
    });
  });

  it('leads to an installation by mood when there is none', async () => {
    forgetMoods();
    const mood = (key: string, title: string, icon: string) => ({
      key,
      titles: { en: title },
      notes: {},
      icon,
      blocks: [],
      preset: [],
    });
    mockIPC((cmd) => {
      if (cmd === 'list_supported_versions') return versions;
      if (cmd !== 'mods_moods') return null;
      return {
        games: [{ game: '1.21.1', loader: 'neoforge' }],
        game: '1.21.1',
        loader: 'neoforge',
        base: { mods: 0, size: 0, projects: [] },
        moods: [mood('adventure', 'Adventure', 'compass'), mood('tech', 'Machines', 'wrench')],
        blocks: [],
        apart: [],
      };
    });
    render(<InstancesView snapshot={snapshot([])} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Machines' }));
    expect(await screen.findByRole('heading', { name: 'Build by mood' })).toBeVisible();
    expect(screen.getByRole('radio', { name: /^Machines/ })).toBeChecked();
    forgetMoods();
  });

  it('asks for no server ads while the feed is switched off', async () => {
    const calls = startBackend({ ads: [ad('1')] });
    const base = snapshotFixture().settings;
    render(
      <InstancesView
        snapshot={snapshot([], { settings: { ...base, feed: { ...base.feed, enabled: false } } })}
      />,
    );
    await screen.findByRole('heading', { name: 'Minecraft 26.3' });
    expect(calls.some((c) => c.cmd.startsWith('feed_'))).toBe(false);
    expect(screen.queryByRole('region', { name: 'Or straight to a server' })).toBeNull();
  });

  it('opens the whole form on what the screen for no installation chose', async () => {
    const calls = startBackend();
    render(<InstancesView snapshot={snapshot([])} />);
    const version = await screen.findByRole('combobox', { name: 'Version' });
    await waitFor(() => {
      expect(version).toHaveValue('26.3');
    });
    fireEvent.change(version, { target: { value: '1.21.1' } });
    fireEvent.click(screen.getByRole('button', { name: 'All settings' }));
    expect(await screen.findByRole('heading', { name: 'New installation' })).toBeVisible();
    await waitFor(() => {
      expect(screen.getByLabelText('Name')).toHaveValue('1.21.1');
    });
    expect(calls.some((c) => c.cmd === 'create_instance')).toBe(false);
  });

  it("opens an installation's settings in place of its details, and comes back", async () => {
    const calls = backend();
    const ready = instance(1, { displayName: 'Survival', health: 'ready' });
    const modded = instance(2, {
      displayName: 'Shaders',
      loader: { kind: 'fabric', version: '0.16.9' },
      maxHeapMib: 6144,
    });
    const { rerender } = render(<InstancesView snapshot={snapshot([ready, modded])} />);
    const open = screen.getByRole('button', { name: 'Installation settings' });
    open.focus();
    fireEvent.click(open);
    // The button went with the details: the settings' title has the focus.
    const title = screen.getByRole('heading', { level: 3, name: 'Installation settings' });
    await waitFor(() => {
      expect(title).toHaveFocus();
    });
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveValue('Survival');
    expect(screen.getByRole('radio', { name: 'Java from the launcher' })).toBeChecked();
    // A game without a mod loader has no loader version; the details' toolbar is gone.
    expect(screen.queryByRole('combobox', { name: 'Fabric version' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Verify files' })).toBeNull();
    expect(screen.getByRole('slider', { name: 'Memory' })).toHaveValue(String(ready.maxHeapMib));

    fireEvent.click(screen.getByRole('button', { name: 'Game folder' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'open_instance_folder')?.args).toMatchObject({
        request: { payload: { instanceId: ready.id, folder: null } },
      });
    });

    // Another installation chosen meanwhile shows its own settings.
    rerender(
      <InstancesView
        snapshot={snapshot([ready, modded], {
          settings: { ...snapshotFixture().settings, selectedInstanceId: modded.id },
        })}
      />,
    );
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveValue('Shaders');
    expect(screen.getByRole('slider', { name: 'Memory' })).toHaveValue('6144');
    expect(screen.getByRole('combobox', { name: 'Fabric version' })).toBeInTheDocument();

    // Back: the details again, with the focus on the button that opened the settings.
    const back = screen.getByRole('button', { name: 'Back to the installation' });
    back.focus();
    fireEvent.click(back);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Installation settings' })).toHaveFocus();
    });
    expect(screen.queryByRole('slider', { name: 'Memory' })).toBeNull();
  });

  it("opens the settings in place from a crash's help", async () => {
    backend();
    const crashed = instance(1, { displayName: 'Survival' });
    const run: RunSummary = {
      runId: 'run-1',
      kind: 'game',
      instanceId: crashed.id,
      state: 'failed',
      startedAt: '2026-10-18T12:00:00Z',
      endedAt: '2026-10-18T12:01:00Z',
      exitCode: -1,
      durationMs: 60_000,
      drainTimedOut: false,
      outputTail: [],
      outputLinesDropped: 0,
      error: null,
      loggingDegraded: false,
      signal: null,
      diagnosis: {
        kind: 'out_of_memory',
        details: { area: 'Java heap space', memory: '2048', suggested: '4096', exitCode: '-1' },
        evidence: [],
        suspects: [],
        report: null,
        actions: ['memory_settings'],
        notes: [],
      },
      server: null,
    };
    render(<InstancesView snapshot={snapshot([crashed], { lastRun: run })} />);
    const change = screen.getByRole('button', { name: 'Memory settings' });
    change.focus();
    fireEvent.click(change);
    await waitFor(() => {
      expect(
        screen.getByRole('heading', { level: 3, name: 'Installation settings' }),
      ).toHaveFocus();
    });
  });

  it('keeps the focus on the menu button while Verify files asks and once the repair runs', async () => {
    const calls = backend();
    const ready = instance(1, { displayName: 'Survival', health: 'ready' });
    const { rerender } = render(<InstancesView snapshot={snapshot([ready])} />);
    const actions = screen.getByRole('button', { name: 'Installation actions' });
    actions.focus();
    fromMenu(/^Verify files/);
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'repair_instance')).toHaveLength(1);
    });
    expect(actions).toHaveFocus();
    // The repair it started runs: Verify files leaves the menu, the focus stays.
    rerender(
      <InstancesView
        snapshot={snapshot([ready], {
          activeOperation: { kind: 'repair', instanceId: ready.id, operationId: 'op-1' },
        })}
      />,
    );
    expect(actions).toHaveFocus();
    fireEvent.click(actions);
    expect(
      within(screen.getByRole('menu')).queryByRole('menuitem', { name: /^Verify files/ }),
    ).toBeNull();
  });
});
