import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  ContentView,
  DocNode,
  ModsCollection,
  ModsHit,
  ModsImportRequest,
  ModsPack,
  ModsPhoneFailCheck,
  ModsPlan,
  ModsProject,
  ModsSearchPage,
  ModsVersion,
  ModsVersionPage,
  ModsVersionsQuery,
} from '../../lib/contracts';
import { contentQueue } from '../../test/contentQueue';
import { strings } from '../../lib/strings';
import { instanceFixture, snapshotFixture, yesterdayNoon } from '../../test/fixtures';
import { PATIENCE_MS } from './AddToCatalog';
import { cannotAdd, installKind } from './helpers';
import { ModsView, type ModsSection } from './ModsView';
import { RichText } from './RichText';

const PICTURE = `https://files-mods.lapi.sh/i/${'a'.repeat(64)}.png`;
const PROJECT = '00000000-0000-4000-8000-000000000001';
const VERSION = '00000000-0000-4000-8000-000000000010';

const fabric = instanceFixture({
  displayName: 'Modded',
  loader: { kind: 'fabric', version: '0.16.14' },
});

const page: ModsSearchPage = {
  total: 1,
  hits: [
    {
      id: PROJECT,
      kind: 'mod',
      slug: 'sodium',
      title: 'Sodium',
      summary: 'Fast rendering',
      icon: PICTURE,
      downloads: 1500,
      status: 'ready',
      updated: 1_760_000_000,
      author: 'jellysquid',
      sources: ['modrinth'],
      loaders: ['fabric', 'quilt'],
      categoryIds: ['mod.optimization'],
      cover: null,
    },
  ],
};

const project: ModsProject = {
  id: PROJECT,
  kind: 'mod',
  slug: 'sodium',
  title: 'Sodium',
  summary: 'Fast rendering',
  body: [
    {
      k: 'p',
      c: [
        { k: 'text', text: 'Read the ' },
        { k: 'a', href: 'https://example.com/wiki', c: [{ k: 'text', text: 'wiki' }] },
      ],
    },
  ],
  license: 'LGPL-3.0',
  icon: null,
  clientSide: 'required',
  serverSide: 'unsupported',
  status: 'ready',
  downloads: 1500,
  followers: 10,
  published: 1_700_000_000,
  updated: 1_760_000_000,
  goneAt: null,
  authors: [{ name: 'jellysquid', role: 'owner' }],
  categories: ['optimization'],
  categoryIds: ['mod.optimization'],
  sources: [{ source: 'modrinth', url: 'https://modrinth.com/mod/sodium' }],
  gallery: [],
};

const version: ModsVersion = {
  id: VERSION,
  projectId: PROJECT,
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

const plan: ModsPlan = {
  items: [
    {
      projectId: PROJECT,
      title: 'Sodium',
      kind: 'mod',
      icon: null,
      versionId: VERSION,
      number: '0.6.0',
      published: 1_760_000_000,
      fileName: 'sodium.jar',
      size: 1024,
      kept: false,
      dependency: false,
      path: 'mods/sodium.jar',
      replaces: null,
      present: false,
    },
  ],
  missing: [],
  conflicts: [],
  misfit: null,
  totalBytes: 1024,
  approval: null,
  turnOn: [],
  problems: [],
  instead: null,
};

const content: ContentView = {
  items: [
    {
      path: 'mods/sodium.jar',
      folder: 'mods',
      name: 'sodium.jar',
      world: null,
      enabled: true,
      size: 1024,
      directory: false,
      projectId: PROJECT,
      versionId: VERSION,
      title: 'Sodium',
      versionNumber: '0.6.0',
      icon: null,
      dependency: false,
      source: null,
      fromPack: false,
      pinned: false,
    },
    {
      path: 'mods/mine.jar.disabled',
      folder: 'mods',
      name: 'mine.jar',
      world: null,
      enabled: false,
      size: 2048,
      directory: false,
      projectId: null,
      versionId: null,
      title: null,
      versionNumber: null,
      icon: null,
      dependency: false,
      source: null,
      fromPack: false,
      pinned: false,
    },
  ],
  worlds: [],
  pack: null,
};

/** An installation with nothing from the catalog in it. */
const NOTHING: ContentView = { items: [], worlds: [], pack: null };
const fresh = { mods_content: () => NOTHING };

/** Game versions newest first, releases before snapshots, as the catalog sends them. */
function newestGame(a: string, b: string): number {
  const release = /^\d+(\.\d+)+$/;
  if (release.test(a) !== release.test(b)) return release.test(a) ? -1 : 1;
  return b.localeCompare(a, 'en', { numeric: true });
}

/** A page of versions as the core answers it, from all of a project's versions. */
function pageFrom(list: ModsVersion[], query: ModsVersionsQuery): ModsVersionPage {
  const matching = list.filter(
    (v) =>
      (query.game === null || v.games.includes(query.game)) &&
      (query.loader === null || v.loaders.includes(query.loader)) &&
      (query.channel === null || v.channel === query.channel),
  );
  const limit = query.limit ?? 50;
  return {
    total: matching.length,
    versions: matching.slice(query.offset, query.offset + limit),
    games: [...new Set(list.flatMap((v) => v.games))].sort(newestGame),
    loaders: [...new Set(list.flatMap((v) => v.loaders))].sort(),
  };
}

type Answers = Record<string, (args: Record<string, unknown>) => unknown>;

/** The snapshot with a launcher account signed in as Alex. */
function signed(base: ReturnType<typeof snapshotFixture>): ReturnType<typeof snapshotFixture> {
  return {
    ...base,
    account: {
      ...base.account,
      launcherAccount: { ...base.account.launcherAccount, id: 'acct-1', nick: 'Alex' },
    },
  };
}

function setup(
  answers: Answers = {},
  start: ModsSection = 'mod',
  instanceId: string | null = fabric.id,
  instances = [fabric],
  signedIn = false,
) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    const payload = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: payload });
    const answer = answers[cmd];
    if (answer !== undefined) return answer(payload);
    // Pages of whatever the test lists as the project's versions.
    if (cmd === 'mods_versions_page') {
      const listed = answers.mods_versions?.(payload) ?? [version];
      return Promise.resolve(listed as ModsVersion[] | Promise<ModsVersion[]>).then((list) =>
        pageFrom(list, payload.query as ModsVersionsQuery),
      );
    }
    switch (cmd) {
      case 'mods_search':
        return page;
      case 'mods_project':
        return project;
      case 'mods_versions':
        return [version];
      case 'mods_plan':
        return plan;
      case 'mods_install':
        return 1;
      case 'mods_needed_by':
      case 'mods_needed_by_many':
        return { neededBy: [], unused: [] };
      case 'mods_set_enabled_many':
      case 'mods_pin_many':
      case 'mods_remove_many':
        return 1;
      case 'mods_content':
        return content;
      case 'mods_updates':
      case 'mods_identify':
      case 'mods_harmful':
      case 'mods_imports':
      case 'mods_similar':
        return [];
      case 'plugin:event|listen':
        return 1;
      case 'get_app_snapshot':
        return snapshotFixture();
      default:
        return null;
    }
  });
  function Harness() {
    const [section, setSection] = useState<ModsSection>(start);
    const [instance, setInstance] = useState<string | null>(instanceId);
    return (
      <ModsView
        snapshot={
          signedIn ? signed(snapshotFixture({ instances })) : snapshotFixture({ instances })
        }
        instanceId={instance}
        section={section}
        onSection={setSection}
        onInstance={setInstance}
      />
    );
  }
  render(<Harness />);
  return calls;
}

/** Chooses an option of a select by its words, as a player would. */
/** Presses an entry of the catalog's ⋯ menu. */
async function fromCatalogMenu(name: string) {
  fireEvent.click(await screen.findByRole('button', { name: 'More' }));
  fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name }));
}

async function fromContentMenu(name: string) {
  fireEvent.click(await screen.findByRole('button', { name: 'More actions for installed files' }));
  fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name }));
}

function chooseOption(select: HTMLElement, name: string) {
  const option = within(select).getByRole<HTMLOptionElement>('option', { name });
  fireEvent.change(select, { target: { value: option.value } });
}

const named = (cmd: string, calls: { cmd: string; args: Record<string, unknown> }[]) =>
  calls.filter((c) => c.cmd === cmd);

describe('RichText', () => {
  it('draws only safe elements and our pictures', () => {
    const onLink = vi.fn();
    const nodes: DocNode[] = [
      { k: 'h1', c: [{ k: 'text', text: 'Title' }] },
      { k: 'img', href: PICTURE, text: 'ours' },
      { k: 'img', href: 'https://tracker.example/p.gif', text: 'theirs' },
      { k: 'a', href: 'javascript:alert(1)', c: [{ k: 'text', text: 'bad link' }] },
      { k: 'script', c: [{ k: 'text', text: 'alert(2)' }] },
      { k: 'a', href: 'https://example.com', c: [{ k: 'text', text: 'good link' }] },
    ];
    const { container } = render(<RichText nodes={nodes} onLink={onLink} />);
    expect(screen.getByRole('heading', { name: 'Title' })).toBeVisible();
    const images = container.querySelectorAll('img');
    expect(images).toHaveLength(1);
    expect(images[0]?.getAttribute('src')).toBe(PICTURE);
    expect(screen.getByText('theirs')).toBeVisible();
    expect(container.querySelector('script')).toBeNull();
    expect(screen.queryByRole('link', { name: 'bad link' })).toBeNull();
    expect(screen.getByText('bad link')).toBeVisible();
    fireEvent.click(screen.getByRole('link', { name: 'good link' }));
    expect(onLink).toHaveBeenCalledWith('https://example.com');
  });

  it('leaves out empty headings and paragraphs and puts headings under the panel’s', () => {
    const nodes: DocNode[] = [
      { k: 'h3', c: [] },
      { k: 'h3', c: [{ k: 'text', text: '  ' }] },
      { k: 'p', c: [{ k: 'text', text: '\n' }] },
      { k: 'h2', c: [{ k: 'text', text: 'Big' }] },
      { k: 'h3', c: [{ k: 'text', text: 'Graphics' }] },
      { k: 'h4', c: [{ k: 'text', text: 'Small' }] },
      { k: 'p', c: [{ k: 'img', href: PICTURE, text: 'only a picture' }] },
    ];
    const { container } = render(<RichText nodes={nodes} onLink={vi.fn()} />);
    expect(container.querySelectorAll('h3, h4, h5, h6')).toHaveLength(3);
    // The project's name is a level 2 heading and its panels' titles level 3.
    expect(screen.getByRole('heading', { name: 'Big', level: 5 })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Graphics', level: 6 })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Small', level: 6 })).toBeVisible();
    expect(container.querySelectorAll('p')).toHaveLength(1);
  });
});

describe('cannotAdd', () => {
  const quilt = instanceFixture({
    displayName: 'Quilted',
    loader: { kind: 'quilt', version: '0.27.0' },
  });
  const vanilla = instanceFixture({ displayName: 'Plain', loader: null });

  it('says why a version cannot go into the installation', () => {
    expect(cannotAdd('mod', version, null)).toBe('Choose an installation at the top first.');
    expect(cannotAdd('mod', version, fabric)).toBeNull();
    // Quilt runs Fabric's mods.
    expect(cannotAdd('mod', version, quilt)).toBeNull();
    expect(cannotAdd('mod', version, vanilla)).toMatch(/“Plain” has no mod loader/);
    const optifine = instanceFixture({
      displayName: 'Fast',
      loader: { kind: 'optifine', version: '1.21.1_HD_U_J1' },
    });
    expect(cannotAdd('mod', version, optifine)).toMatch(/“Fast” runs OptiFine on its own/);
    // Shaders go in.
    expect(cannotAdd('shader', version, optifine)).toBeNull();
    expect(cannotAdd('mod', { ...version, loaders: ['forge', 'neoforge'] }, fabric)).toBe(
      'This version is for Forge, NeoForge, but “Modded” uses Fabric.',
    );
    expect(
      cannotAdd(
        'mod',
        { ...version, games: ['1.20.1', '1.20.2', '1.20.3', '1.20.4', '1.20.5'] },
        fabric,
      ),
    ).toBe(
      'This version is for Minecraft 1.20.1, 1.20.2, 1.20.3, 1.20.4…, but “Modded” is on 1.21.1.',
    );
    expect(
      cannotAdd(
        'mod',
        { ...version, files: version.files.map((f) => ({ ...f, held: true })) },
        fabric,
      ),
    ).toMatch(/malware check/);
    expect(cannotAdd('mod', { ...version, files: [] }, fabric)).toBe('This version has no file.');
    // A mod for no loader (OptiFine without Forge).
    expect(cannotAdd('mod', { ...version, loaders: [] }, fabric)).toBe(
      'This version doesn’t work with any mod loader, so it can’t be added to an installation.',
    );
    // Other kinds only warn about the game version, and need no loader.
    expect(
      cannotAdd('resourcepack', { ...version, games: ['1.8.9'], loaders: [] }, vanilla),
    ).toBeNull();
  });

  it('lets a mod’s data pack version into a world of any installation', () => {
    const datapack = { ...version, loaders: ['datapack'] };
    expect(installKind('mod', datapack)).toBe('datapack');
    expect(installKind('mod', { ...version, loaders: ['datapack', 'fabric'] })).toBe('mod');
    expect(installKind('mod', { ...version, loaders: [] })).toBe('mod');
    expect(installKind('resourcepack', datapack)).toBe('resourcepack');
    expect(cannotAdd(installKind('mod', datapack), datapack, vanilla)).toBeNull();
  });
});

describe('ModsView', () => {
  it('searches with the installation’s game version and loader', async () => {
    const calls = setup();
    expect(await screen.findByText('Sodium')).toBeVisible();
    expect(screen.getByText('by \u2068jellysquid\u2069')).toBeVisible();
    const query = named('mods_search', calls)[0]?.args.query as Record<string, unknown>;
    expect(query).toMatchObject({ kind: 'mod', game: '1.21.1', loader: 'fabric', offset: 0 });

    fireEvent.click(
      within(screen.getByRole('group', { name: 'Loader' })).getByRole('button', {
        name: 'Any',
      }),
    );
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({ loader: null });
  });

  it('opens a project and adds a version with what it needs', async () => {
    const queue = contentQueue();
    const calls = setup({ ...fresh, ...queue.answers });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    expect(await within(article).findByText(/Not in the catalog yet/)).toBeVisible();
    // The tile pressed is gone: the focus is on the project's name.
    await waitFor(() => {
      expect(within(article).getByRole('heading', { level: 2, name: 'Sodium' })).toHaveFocus();
    });
    // Pages of versions: all of them counted, then the ones for the installation's game.
    expect(named('mods_versions', calls)).toHaveLength(0);
    const queries = named('mods_versions_page', calls).map((c) => c.args);
    expect(queries).toContainEqual({
      project: PROJECT,
      query: { game: null, loader: null, channel: null, offset: 0, limit: 1 },
    });
    expect(queries).toContainEqual({
      project: PROJECT,
      query: { game: '1.21.1', loader: null, channel: null, offset: 0, limit: 100 },
    });
    expect(
      within(article).getByText('Latest for Minecraft \u20681.21.1\u2069 · Fabric'),
    ).toBeVisible();
    expect(within(article).getByText(/^Updated /)).toBeVisible();

    fireEvent.click(
      await within(article).findByRole('button', { name: 'Add \u20680.6.0\u2069 to installation' }),
    );
    const dialog = await screen.findByRole('dialog', { name: 'Add Sodium to Modded' });
    expect(await within(dialog).findByText('mods/sodium.jar')).toBeVisible();
    expect(within(dialog).getByText(/Download size: 1.0 KiB/)).toBeVisible();
    expect(within(dialog).getByText('Will download from source')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Install' }));
    // It goes to "Downloads": the dialog closes at once.
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Add Sodium to Modded' })).toBeNull();
    });
    expect(queue.queued).toEqual([
      {
        instanceId: fabric.id,
        title: 'Sodium',
        work: { kind: 'mods', version: VERSION, world: null, replaces: null },
      },
    ]);
    expect(named('mods_install', calls)).toHaveLength(0);
  });

  it('warns of what the mods’ files say and offers a version that runs', async () => {
    const OTHER = '00000000-0000-4000-8000-000000000099';
    const queue = contentQueue();
    setup({
      ...fresh,
      ...queue.answers,
      mods_plan: (args) =>
        (args.payload as { version: string }).version === OTHER
          ? plan
          : {
              ...plan,
              instead: { versionId: OTHER, number: '0.5.9' },
              problems: [
                {
                  kind: 'wrong',
                  titles: ['Sodium'],
                  id: 'fabricloader',
                  versions: ['>=0.17'],
                  found: '0.16.14',
                  from: null,
                  loader: null,
                },
                {
                  kind: 'missing',
                  titles: ['Sodium'],
                  id: 'cloth-config',
                  versions: ['>=15', '<12'],
                  found: null,
                  from: null,
                  loader: null,
                },
              ],
            },
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    fireEvent.click(
      await within(article).findByRole('button', { name: 'Add \u20680.6.0\u2069 to installation' }),
    );
    const dialog = await screen.findByRole('dialog', { name: 'Add Sodium to Modded' });
    const strip = (text: string | null) => (text ?? '').replace(/[\u2068\u2069]/g, '');
    const items = (await within(dialog).findAllByRole('listitem')).map((li) =>
      strip(li.textContent),
    );
    expect(items).toContain('Sodium needs Fabric Loader >=0.17, but the installation has 0.16.14.');
    expect(items).toContain(
      'Sodium needs cloth-config >=15 or <12, but it isn’t in the installation.',
    );
    // A warning, not a block.
    expect(within(dialog).getByRole('button', { name: 'Install' })).toBeEnabled();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Use version 0.5.9' }));
    await waitFor(() => {
      expect(within(dialog).queryByRole('button', { name: 'Use version 0.5.9' })).toBeNull();
    });
    expect(within(dialog).queryByText(/Fabric Loader/)).toBeNull();
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(queue.queued[0]?.work).toMatchObject({ kind: 'mods', version: OTHER });
    });
  });

  it('says why no version can be added', async () => {
    setup({ ...fresh, mods_versions: () => [{ ...version, loaders: ['forge'] }] });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    const add = await within(article).findByRole('button', { name: 'Add to installation' });
    expect(add).toBeDisabled();
    const reason = 'This version is for Forge, but “Modded” uses Fabric.';
    expect(add).toHaveAttribute('title', reason);
    // A disabled button gets no hover everywhere: its wrapper says it too, and the
    // line under it in words.
    expect(add.parentElement).toHaveAttribute('title', reason);
    expect(add).toHaveAccessibleDescription(reason);
    expect(within(article).getByText(reason)).toBeVisible();
    // The row says it too, to a screen reader, instead of a button.
    const row = (await within(article).findByRole('rowheader', { name: /0\.6\.0/ })).closest('tr');
    expect(row).toHaveTextContent(`Not for this installation: ${reason}`);
    expect(within(row as HTMLElement).queryByRole('button', { name: /Add version/ })).toBeNull();
  });

  it('adds a map as a new world', async () => {
    const queue = contentQueue();
    const calls = setup({
      ...fresh,
      mods_project: () => ({ ...project, kind: 'world', title: 'Sky' }),
      mods_versions: () => [
        {
          ...version,
          loaders: [],
          files: [{ name: 'sky.zip', size: 2048, sha256: null, primary: true, url: null }],
        },
      ],
      mods_world_plan: () => ({ name: 'Sky (2)', size: 2048, kept: false, approval: null }),
      ...queue.answers,
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sky' });
    fireEvent.click(
      await within(article).findByRole('button', { name: 'Add \u20680.6.0\u2069 to installation' }),
    );
    const dialog = await screen.findByRole('dialog', { name: 'Add the map Sky to Modded' });
    expect(await within(dialog).findByText(/new world, “Sky \(2\)” \(2.0 KiB\)/)).toBeVisible();
    expect(within(dialog).getByText(/The catalog needs to download the map/)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add map' }));
    // It goes to "Downloads": the dialog closes at once.
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Add the map Sky to Modded' })).toBeNull();
    });
    expect(named('mods_world_plan', calls)[0]?.args).toEqual({
      payload: { instanceId: fabric.id, version: VERSION },
    });
    expect(queue.queued).toEqual([
      { instanceId: fabric.id, title: 'Sky', work: { kind: 'world', version: VERSION } },
    ]);
  });

  it('lists the versions made for the installation first, and filters them', async () => {
    const v = (n: number, games: string[], loaders: string[], extra: Partial<ModsVersion>) => ({
      ...version,
      id: `00000000-0000-4000-8000-0000000000${String(20 + n)}`,
      number: `0.${String(n)}`,
      name: `Sodium 0.${String(n)}`,
      published: 1_760_000_000 - n,
      games,
      loaders,
      ...extra,
    });
    const calls = setup({
      ...fresh,
      mods_versions: () => [
        v(1, ['1.20.1'], ['fabric'], {}),
        v(2, ['1.21.1'], ['forge'], { channel: 'beta', pcOnly: ['windows', 'macos', 'linux'] }),
        v(3, ['1.21.1', '1.21'], ['fabric', 'quilt'], {
          saved: 'all',
          phone: [
            {
              game: '1.21.1',
              loader: 'fabric',
              loaderVersion: '0.20.1',
              phones: 3,
              passed: 3,
              at: 1_762_740_000,
            },
          ],
        }),
      ],
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    // The panel takes the place of its placeholder once the versions are counted.
    const panel = () => within(article).getByRole('region', { name: 'Versions' });
    const numbers = () =>
      within(panel())
        .queryAllByRole('rowheader')
        .map((cell) => cell.textContent);
    // What fits first, then the rest, newest first; the rest say why they do not fit.
    await waitFor(() => {
      expect(numbers()).toEqual(['0.3', '0.1', '0.2']);
    });
    const versions = panel();
    expect(within(versions).getByRole('status')).toHaveTextContent('3 versions, 1 fits');
    expect(within(versions).getByText('In the catalog')).toBeVisible();
    // A computer shows no phone marks: no phones' check, no "Computers only".
    expect(within(versions).queryByText('Checked on a phone')).toBeNull();
    expect(within(versions).queryByText('Computers only')).toBeNull();
    expect(
      within(versions).getByRole('button', { name: 'Add version \u20680.3\u2069' }),
    ).toBeVisible();
    expect(within(versions).queryByRole('button', { name: /Add version \u20680\.1/ })).toBeNull();
    expect(within(versions).getAllByText(/^Not for this installation: /)).toHaveLength(2);
    // The card adds the one that fits.
    expect(
      within(article).getByRole('button', { name: 'Add \u20680.3\u2069 to installation' }),
    ).toBeEnabled();
    // "Only for" leaves out the rest, and gives them back.
    const only = within(versions).getByRole('switch', { name: 'Only for “\u2068Modded\u2069”' });
    fireEvent.click(only);
    expect(numbers()).toEqual(['0.3']);
    fireEvent.click(only);
    expect(numbers()).toEqual(['0.3', '0.1', '0.2']);

    const game = within(versions).getByLabelText('Game version');
    expect(
      within(game)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['Any game version', '1.21.1', '1.21', '1.20.1']);
    const loaders = within(versions).getByRole('group', { name: 'Loader' });
    expect(
      within(loaders)
        .getAllByRole('button')
        .map((b) => b.textContent),
    ).toEqual(['Any', 'Fabric', 'Forge', 'Quilt']);

    fireEvent.change(game, { target: { value: '1.20.1' } });
    await waitFor(() => {
      expect(numbers()).toEqual(['0.1']);
    });
    expect(named('mods_versions_page', calls).at(-1)?.args.query).toEqual({
      game: '1.20.1',
      loader: null,
      channel: null,
      offset: 0,
      limit: 50,
    });
    expect(within(versions).getByRole('status')).toHaveTextContent('1 version, 0 fit');
    fireEvent.click(
      within(versions).getByRole('switch', { name: 'Only for “\u2068Modded\u2069”' }),
    );
    expect(within(versions).getByText('No version here fits “\u2068Modded\u2069”.')).toBeVisible();
    fireEvent.click(within(versions).getByRole('button', { name: 'Show all' }));
    await waitFor(() => {
      expect(numbers()).toEqual(['0.3', '0.1', '0.2']);
    });
    expect(within(versions).getByRole('switch')).not.toBeChecked();

    fireEvent.click(
      within(within(versions).getByRole('group', { name: 'Type' })).getByRole('button', {
        name: 'Alpha',
      }),
    );
    expect(
      await within(versions).findByText('No versions match the selected filters.'),
    ).toBeVisible();
    fireEvent.click(within(versions).getByRole('button', { name: 'Show all' }));
    await waitFor(() => {
      expect(numbers()).toHaveLength(3);
    });
  });

  it('does not install while something is missing or in the way', async () => {
    setup({
      ...fresh,
      mods_plan: () => ({
        ...plan,
        missing: [{ projectId: null, title: 'Fabric API' }],
        conflicts: [{ path: 'mods/sodium.jar', reason: 'name_taken', title: null }],
      }),
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    fireEvent.click(
      await within(article).findByRole('button', { name: 'Add \u20680.6.0\u2069 to installation' }),
    );
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Fabric API')).toBeVisible();
    expect(within(dialog).getByText(/mods\/sodium.jar is already in the folder/)).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Install' })).toBeDisabled();
  });

  it('says when a metered connection asks first', async () => {
    setup({
      ...fresh,
      mods_plan: () => ({
        ...plan,
        approval: { bytes: 1024, files: 1, reason: 'large', monthBytes: 0, monthlyLimitMib: 0 },
      }),
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    fireEvent.click(
      await within(article).findByRole('button', { name: 'Add \u20680.6.0\u2069 to installation' }),
    );
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Download 1.0 KiB?')).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Install' })).toBeEnabled();
  });

  it('asks before opening a link from a description', async () => {
    const calls = setup();
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    fireEvent.click(await screen.findByRole('link', { name: 'wiki' }));
    const dialog = screen.getByRole('dialog', { name: 'Open this link?' });
    expect(within(dialog).getByText('https://example.com/wiki')).toBeVisible();
    expect(named('mods_open_link', calls)).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Open in browser' }));
    await waitFor(() => {
      expect(named('mods_open_link', calls)[0]?.args).toEqual({ url: 'https://example.com/wiki' });
    });
  });

  it('shows an empty installation what fills it and opens that section of the catalog', async () => {
    setup({ mods_content: () => ({ ...content, items: [], pack: null }) }, 'installed');
    const empty = await screen.findByRole('region', { name: 'Nothing here yet' });
    expect(
      within(empty).getByText(/Mods, resource packs and shaders you add to this installation/),
    ).toBeVisible();
    for (const name of ['Mods', 'Resource packs', 'Shaders', 'Data packs']) {
      expect(within(empty).getByRole('button', { name })).toBeVisible();
    }
    fireEvent.click(within(empty).getByRole('button', { name: 'Shaders' }));
    expect(await screen.findByRole('tab', { name: 'Shaders', selected: true })).toBeVisible();
  });

  it("shows the launcher skins mod as the catalog does, its switch the installation's", async () => {
    const ours = {
      ...(content.items[1] as (typeof content.items)[number]),
      path: 'mods/fenekskins-fabric-1.21.1-1.0.39.jar',
      name: 'fenekskins-fabric-1.21.1-1.0.39.jar',
      enabled: true,
      title: 'Fenek Skins',
      versionNumber: '1.0.39',
      launcherMod: true,
    };
    const calls = setup({ mods_content: () => ({ ...content, items: [ours] }) }, 'installed');
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    const row = within(mods).getByText('Fenek Skins').closest('li') as HTMLElement;
    expect(within(row).queryByText('Added by hand')).toBeNull();
    expect(within(row).getByText(/Fenek Studio/)).toBeVisible();
    expect(within(row).queryByRole('button', { name: 'Remove' })).toBeNull();
    expect(within(row).getByRole('button', { name: 'In the catalog' })).toBeVisible();
    fireEvent.click(within(row).getByRole('switch', { name: '\u2068Fenek Skins\u2069 is on' }));
    await waitFor(() => {
      expect(named('mods_set_enabled', calls)).toHaveLength(1);
    });
    const toggle = named('mods_set_enabled', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(toggle.payload).toEqual({
      instanceId: fabric.id,
      path: 'mods/fenekskins-fabric-1.21.1-1.0.39.jar',
      enabled: false,
    });
  });

  it('lists, turns off and removes what an installation holds', async () => {
    const calls = setup({}, 'installed');
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    expect(within(mods).getByText('Sodium')).toBeVisible();
    expect(within(mods).getByText('Added by hand')).toBeVisible();
    expect(within(mods).getByText('Off')).toBeVisible();

    fireEvent.click(within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' }));
    await waitFor(() => {
      expect(named('mods_set_enabled', calls)).toHaveLength(1);
    });
    const toggle = named('mods_set_enabled', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(toggle.payload).toEqual({
      instanceId: fabric.id,
      path: 'mods/sodium.jar',
      enabled: false,
    });

    const removeButtons = within(mods).getAllByRole('button', { name: 'Remove' });
    fireEvent.click(removeButtons[1] as HTMLElement);
    expect(named('mods_remove', calls)).toHaveLength(0);
    fireEvent.click(await within(mods).findByRole('button', { name: 'Remove file' }));
    await waitFor(() => {
      expect(named('mods_remove', calls)).toHaveLength(1);
    });
    const removed = named('mods_remove', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(removed.payload).toEqual({
      instanceId: fabric.id,
      path: 'mods/mine.jar.disabled',
      withoutCopy: false,
    });
  });

  it('names a modpack’s files as the catalog knows them, without a check', async () => {
    const calls = setup(
      {
        mods_content: () => ({
          ...content,
          items: content.items.map((i, n) =>
            n === 1 ? { ...i, path: 'mods/mine.jar', enabled: true, fromPack: true } : i,
          ),
        }),
        mods_identify: () => [
          {
            path: 'mods/mine.jar',
            projectId: '00000000-0000-4000-8000-000000000002',
            versionId: '00000000-0000-4000-8000-000000000020',
            title: 'Fabric API',
            icon: PICTURE,
            versionNumber: '0.100.0',
          },
        ],
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    expect(await within(mods).findByText('Fabric API')).toBeVisible();
    expect(within(mods).getByText('0.100.0')).toBeVisible();
    expect(within(mods).getByText('From the modpack')).toBeVisible();
    expect(
      within(mods).getByRole('switch', { name: '\u2068Fabric API\u2069 is on' }),
    ).toBeVisible();
    expect(mods.querySelector(`img[src="${PICTURE}"]`)).not.toBeNull();
    expect(within(mods).getAllByRole('button', { name: 'In the catalog' })).toHaveLength(2);
    expect(named('mods_identify', calls)[0]?.args).toEqual({ instanceId: fabric.id });
    // Asked without the player pressing anything.
    expect(named('mods_updates', calls)).toHaveLength(0);
  });

  it('keeps file names when the catalog cannot be asked', async () => {
    setup(
      {
        mods_identify: () => Promise.reject(new Error('offline')),
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    expect(within(mods).getByText('mine.jar')).toBeVisible();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says where a file came from, the name and version a file by hand gives itself, and what the jars say', async () => {
    const calls = setup(
      {
        mods_content: () => ({
          ...content,
          items: content.items.map((i, n) => (n === 0 ? { ...i, source: 'modrinth' } : i)),
        }),
        mods_folder_check: () => ({
          problems: [
            {
              kind: 'missing',
              titles: ['mine.jar'],
              id: 'cloth-config',
              versions: [],
              found: null,
              from: null,
              loader: null,
            },
          ],
          own: [{ path: 'mods/mine.jar.disabled', name: 'Mine Mod', version: '2.4.1' }],
        }),
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    expect(
      within(mods).getByText(
        (_, element) =>
          element?.tagName === 'SPAN' &&
          element.textContent.startsWith('\u2068Modrinth\u2069 · mods/sodium.jar'),
      ),
    ).toBeVisible();
    expect(await within(mods).findByText('2.4.1')).toBeVisible();
    // A file the catalog does not know goes by the name its mod gives itself.
    expect(within(mods).getByText('Mine Mod')).toBeVisible();
    expect(within(mods).queryByText('mine.jar')).toBeNull();
    // The catalog's own version wins over the jar's.
    expect(within(mods).getByText('0.6.0')).toBeVisible();
    expect(
      screen.getByText('Going by the mod files, these problems may stop the game from starting:'),
    ).toBeVisible();
    expect(screen.getByText(/mine\.jar.* needs .*cloth-config/)).toBeVisible();
    expect(named('mods_folder_check', calls)[0]?.args).toEqual({ instanceId: fabric.id });
  });

  it('keeps the offers when a file is turned off, at its new path', async () => {
    let off = false;
    const calls = setup(
      {
        mods_content: () => ({
          ...content,
          items: content.items.map((i, n) =>
            n === 0 && off ? { ...i, path: 'mods/sodium.jar.disabled', enabled: false } : i,
          ),
        }),
        mods_set_enabled: () => {
          off = true;
          return null;
        },
        mods_updates: () => [
          {
            path: 'mods/sodium.jar',
            projectId: PROJECT,
            fromVersionId: VERSION,
            toVersionId: '00000000-0000-4000-8000-000000000011',
            toNumber: '0.6.1',
          },
        ],
      },
      'installed',
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('Update: \u20680.6.1\u2069')).toBeVisible();
    const mods = screen.getByRole('region', { name: /^Mods \d/ });
    fireEvent.click(within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' }));
    await waitFor(() => {
      expect(within(mods).getAllByText('Off')).toHaveLength(2);
    });
    expect(screen.getByText('Update: \u20680.6.1\u2069')).toBeVisible();
    expect(named('mods_updates', calls)).toHaveLength(1);
    fireEvent.click(within(mods).getByRole('button', { name: 'Update' }));
    await waitFor(() => {
      expect(named('mods_plan', calls)).toHaveLength(1);
    });
    expect(named('mods_plan', calls)[0]?.args.payload).toMatchObject({
      replaces: 'mods/sodium.jar.disabled',
    });
  });

  it('warns about files the catalog marks as malware and removes one', async () => {
    const calls = setup({ mods_harmful: () => ['mods/mine.jar.disabled'] }, 'installed');
    expect(await screen.findByText('Harmful files found')).toBeVisible();
    expect(screen.getByText(/marked these files as malware/)).toBeVisible();
    // The warning comes before the list, its button first.
    const remove = screen.getAllByRole('button', { name: 'Remove' })[0] as HTMLElement;
    fireEvent.click(remove);
    await waitFor(() => {
      expect(named('mods_remove', calls)).toHaveLength(1);
    });
    const removed = named('mods_remove', calls)[0]?.args.request as {
      payload: Record<string, unknown>;
    };
    expect(removed.payload).toEqual({
      instanceId: fabric.id,
      path: 'mods/mine.jar.disabled',
      withoutCopy: false,
    });
  });

  it('does not offer a version the malware check holds back', async () => {
    const held: ModsVersion = {
      ...version,
      saved: 'all',
      files: [
        {
          name: 'sodium.jar',
          size: 1024,
          sha256: 'a'.repeat(64),
          primary: true,
          url: null,
          held: true,
          checked: false,
        },
      ],
    };
    setup({ mods_versions: () => [held] });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    expect(await within(article).findByText(/on hold after a malware check/)).toBeVisible();
    expect(within(article).queryByText('In the catalog')).toBeNull();
    expect(within(article).getByRole('button', { name: 'Add to installation' })).toBeDisabled();
  });

  it('says which mods need one before it is turned off or removed', async () => {
    const calls = setup(
      {
        mods_needed_by: () => ({
          neededBy: ['Iris'],
          unused: [{ path: 'mods/lib.jar', title: 'Library' }],
        }),
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    fireEvent.click(within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' }));
    expect(
      await within(mods).findByText(
        'These mods need it: \u2068Iris\u2069. They won’t start without it.',
      ),
    ).toBeVisible();
    expect(named('mods_set_enabled', calls)).toHaveLength(0);
    fireEvent.click(within(mods).getByRole('button', { name: 'Cancel' }));
    expect(within(mods).queryByText(/Needed by/)).toBeNull();
    fireEvent.click(within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' }));
    fireEvent.click(await within(mods).findByRole('button', { name: 'Turn off anyway' }));
    await waitFor(() => {
      expect(named('mods_set_enabled', calls)).toHaveLength(1);
    });

    // Removing: what only it needed goes too, unless the player says not.
    fireEvent.click(within(mods).getAllByRole('button', { name: 'Remove' })[0] as HTMLElement);
    const also = await within(mods).findByRole('checkbox', {
      name: 'Also remove the things only it needed: \u2068Library\u2069',
    });
    expect(also).toBeChecked();
    fireEvent.click(within(mods).getByRole('button', { name: 'Remove file' }));
    await waitFor(() => {
      expect(named('mods_remove', calls)).toHaveLength(2);
    });
    const paths = named('mods_remove', calls).map(
      (c) => (c.args.request as { payload: { path: string } }).payload.path,
    );
    expect(paths).toEqual(['mods/sodium.jar', 'mods/lib.jar']);
  });

  it('offers updates of what the catalog knows', async () => {
    const calls = setup(
      {
        mods_updates: () => [
          {
            path: 'mods/sodium.jar',
            projectId: PROJECT,
            fromVersionId: VERSION,
            toVersionId: '00000000-0000-4000-8000-000000000011',
            toNumber: '0.6.1',
          },
        ],
      },
      'installed',
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('Update: \u20680.6.1\u2069')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Update' }));
    await screen.findByRole('dialog');
    await waitFor(() => {
      expect(named('mods_plan', calls)).toHaveLength(1);
    });
    expect(named('mods_plan', calls)[0]?.args.payload).toMatchObject({
      version: '00000000-0000-4000-8000-000000000011',
      replaces: 'mods/sodium.jar',
    });
  });

  it('says what a check found at the toolbar, and updates everything with the focus kept', async () => {
    const offers = [
      {
        path: 'mods/sodium.jar',
        projectId: PROJECT,
        fromVersionId: VERSION,
        toVersionId: '00000000-0000-4000-8000-000000000011',
        toNumber: '0.6.1',
      },
      {
        path: 'mods/mine.jar.disabled',
        projectId: PROJECT,
        fromVersionId: VERSION,
        toVersionId: '00000000-0000-4000-8000-000000000012',
        toNumber: '2.0',
      },
    ];
    // The first check and the first install wait for the test; so does the check after
    // "Update all", which then finds nothing.
    const answers: ((found: typeof offers) => void)[] = [];
    // The queue's job is over when the test says.
    const queue = contentQueue();
    let installed: () => void = () => undefined;
    const over = new Promise<void>((resolve) => {
      installed = resolve;
    });
    const calls = setup(
      {
        mods_updates: () =>
          new Promise<typeof offers>((resolve) => {
            answers.push(resolve);
          }),
        ...queue.answers,
        get_app_snapshot: () => over.then(queue.answers.get_app_snapshot),
      },
      'installed',
    );
    const check = await screen.findByRole('button', { name: 'Check for updates' });
    check.focus();
    fireEvent.click(check);
    // Checking, it waits but keeps the focus (a disabled button drops it in WebView2).
    expect(check).toHaveAttribute('aria-busy', 'true');
    expect(check).toHaveAttribute('aria-disabled', 'true');
    expect(check).toHaveFocus();
    fireEvent.click(check);
    expect(named('mods_updates', calls)).toHaveLength(1);
    answers[0]?.(offers);
    expect(await screen.findByText('2 files have updates.')).toBeVisible();

    const all = screen.getByRole('button', { name: 'Update all (2)' });
    all.focus();
    fireEvent.click(all);
    expect(await screen.findByText('Updating 0 of 2…')).toHaveAttribute('role', 'status');
    expect(all).toHaveAttribute('aria-disabled', 'true');
    expect(all).toHaveFocus();
    fireEvent.click(all);
    await waitFor(() => {
      expect(queue.queued).toHaveLength(1);
    });
    expect(queue.queued[0]?.work).toEqual({
      kind: 'update_all',
      steps: offers.map((o) => ({ path: o.path, toVersionId: o.toVersionId })),
    });
    installed();
    // While the check after it runs, the old offers are not said again.
    expect(await screen.findByText('Everything’s up to date.')).toHaveAttribute('role', 'status');
    // Nothing is offered until the check answers: the button goes, and the focus goes
    // back to Check.
    expect(screen.queryByRole('button', { name: /Update all/ })).toBeNull();
    await waitFor(() => {
      expect(check).toHaveFocus();
    });
    expect(check).toHaveAttribute('aria-busy', 'true');
    expect(named('mods_updates', calls)).toHaveLength(2);
    answers[1]?.([]);
    // What "Update all" did, then what the check after it found, in the same line.
    expect(
      await screen.findByText(
        'Everything’s up to date. Everything the catalog knows about is up to date.',
      ),
    ).toHaveAttribute('role', 'status');
  });

  it('keeps the focus on a switch while its file is renamed, and greys out while the game runs', async () => {
    let off = false;
    const calls = setup(
      {
        mods_set_enabled: () => {
          off = true;
          return null;
        },
        // Turned off, the file gets its ".disabled" name.
        mods_content: () =>
          off
            ? {
                ...content,
                items: content.items.map((i, n) =>
                  n === 0 ? { ...i, path: 'mods/sodium.jar.disabled', enabled: false } : i,
                ),
              }
            : content,
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    const sodium = within(mods).getByRole('switch', { name: '⁨Sodium⁩ is on' });
    sodium.focus();
    fireEvent.click(sodium);
    await waitFor(() => {
      expect(named('mods_set_enabled', calls)).toHaveLength(1);
    });
    await waitFor(() => {
      expect(sodium).not.toBeChecked();
    });
    // The same switch, still in its row, still with the focus.
    expect(sodium).toBeInTheDocument();
    expect(sodium).toHaveFocus();
    cleanup();

    // While the game runs nothing here changes, and the controls look it.
    setup({}, 'installed', fabric.id, [{ ...fabric, busy: true }]);
    const busy = await screen.findByRole('region', { name: /^Mods \d/ });
    expect(
      screen.getByText('The installation is busy. Your changes will be applied once it’s free.'),
    ).toBeVisible();
    expect(within(busy).getByRole('switch', { name: '⁨Sodium⁩ is on' })).toBeDisabled();
    for (const button of within(busy).getAllByRole('button', { name: 'Remove' })) {
      expect(button).toBeDisabled();
    }
    expect(screen.getByRole('button', { name: 'Check for updates' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Select' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'More actions for installed files' }));
    expect(
      within(screen.getByRole('menu')).queryByRole('menuitem', { name: 'Save as a modpack' }),
    ).toBeNull();
  });

  it('gives the focus to Check for updates once a harmful file it removed is gone', async () => {
    let removed = false;
    let harmful: (paths: string[]) => void = () => undefined;
    setup(
      {
        mods_remove: () => {
          removed = true;
          return null;
        },
        // The warning's list comes back after the folder's.
        mods_harmful: () =>
          removed
            ? new Promise<string[]>((resolve) => {
                harmful = resolve;
              })
            : ['mods/mine.jar.disabled'],
      },
      'installed',
    );
    expect(await screen.findByText('Harmful files found')).toBeVisible();
    const remove = screen.getAllByRole('button', { name: 'Remove' })[0] as HTMLElement;
    remove.focus();
    fireEvent.click(remove);
    await waitFor(() => {
      expect(removed).toBe(true);
    });
    harmful([]);
    await waitFor(() => {
      expect(screen.queryByText('Harmful files found')).toBeNull();
    });
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Check for updates' })).toHaveFocus();
    });
  });

  it('asks in place before removing or turning off, and gives the focus back to what asked', async () => {
    setup(
      {
        mods_needed_by: () => ({ neededBy: ['Iris'], unused: [] }),
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    const remove = within(mods).getAllByRole('button', { name: 'Remove' })[1] as HTMLElement;
    // Each row's buttons are told apart by the row's name.
    expect(remove).toHaveAccessibleDescription('mine.jar');
    remove.focus();
    fireEvent.click(remove);
    const question = await within(mods).findByRole('alertdialog', { name: 'mine.jar' });
    expect(question).toHaveAccessibleDescription(
      'Remove \u2068mine.jar\u2069 from the installation? The file will be deleted. ' +
        'These mods need it: \u2068Iris\u2069. They won’t start without it.',
    );
    await waitFor(() => {
      expect(question).toHaveFocus();
    });
    fireEvent.click(within(question).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(within(mods).getAllByRole('button', { name: 'Remove' })[1]).toHaveFocus();
    });

    const sodium = within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' });
    sodium.focus();
    fireEvent.click(sodium);
    const off = await within(mods).findByRole('alertdialog', { name: 'Sodium' });
    fireEvent.keyDown(off, { key: 'Escape' });
    await waitFor(() => {
      expect(sodium).toHaveFocus();
    });
  });

  it('says which worlds hold the blocks of a mod before it goes, even when nothing needs it', async () => {
    let removed = false;
    setup(
      {
        mods_needed_by: () => ({ neededBy: [], unused: [], worlds: ['Home', '<b>Base</b>'] }),
        mods_remove: () => {
          removed = true;
          return null;
        },
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    // Turning it off asks too: the game drops the blocks of a mod that is off.
    fireEvent.click(within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' }));
    const off = await within(mods).findByRole('alertdialog', { name: 'Sodium' });
    expect(off).toHaveTextContent(
      'Its blocks are in these worlds: \u2068Home\u2069, \u2068<b>Base</b>\u2069. ' +
        'Without this mod, the blocks will disappear the next time the game saves those worlds.',
    );
    expect(off.querySelector('b')).toBeNull();
    fireEvent.click(within(off).getByRole('button', { name: 'Cancel' }));

    fireEvent.click(within(mods).getAllByRole('button', { name: 'Remove' })[1] as HTMLElement);
    const question = await within(mods).findByRole('alertdialog', { name: 'mine.jar' });
    expect(question).toHaveTextContent('Its blocks are in these worlds');
    fireEvent.click(within(question).getByRole('button', { name: 'Remove file' }));
    await waitFor(() => {
      expect(removed).toBe(true);
    });
  });

  it('asks before a mod goes when not every world could be looked through', async () => {
    let off = false;
    setup(
      {
        mods_needed_by: () => ({ neededBy: [], unused: [], worlds: [], worldsUnchecked: true }),
        mods_set_enabled: () => {
          off = true;
          return null;
        },
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    fireEvent.click(within(mods).getByRole('switch', { name: '\u2068Sodium\u2069 is on' }));
    const question = await within(mods).findByRole('alertdialog', { name: 'Sodium' });
    expect(question).toHaveTextContent('The launcher couldn’t look through every world in time.');
    expect(off).toBe(false);
  });

  it('shows a letter for a file without a picture, and says when the folder cannot open', async () => {
    const calls = setup(
      {
        open_instance_folder: () => {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'PERMISSION_DENIED', message: 'The folder cannot be opened.' };
        },
      },
      'installed',
    );
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    expect(within(mods).getByText('M')).toHaveAttribute('aria-hidden', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Open mods folder' }));
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(named('open_instance_folder', calls)[0]?.args).toMatchObject({
      request: { payload: { instanceId: fabric.id, folder: 'mods' } },
    });
  });

  it('adds to the catalog by name and lets the player choose', async () => {
    const request: ModsImportRequest = {
      id: '00000000-0000-4000-8000-000000000099',
      input: 'sodium',
      state: 'choosing',
      error: null,
      projectId: null,
      candidates: [
        {
          source: 'modrinth',
          id: 'AANobbMI',
          kind: 'mod',
          title: 'Sodium',
          summary: 'Fast',
          author: 'jellysquid',
          downloads: 10,
          projectId: null,
          icon: PICTURE,
          banner: PICTURE,
        },
      ],
      created: 1,
      finished: null,
    };
    const calls = setup({
      mods_import: () => request,
      mods_choose: () => ({ ...request, state: 'importing', candidates: [] }),
    });
    fireEvent.change(await screen.findByLabelText('Search'), { target: { value: 'sodium' } });
    await fromCatalogMenu('Add to the catalog');
    const dialog = screen.getByRole('dialog', { name: 'Add to the catalog' });
    expect(within(dialog).getByLabelText('Link or name')).toHaveValue('sodium');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Search on Modrinth' }));
    expect(await within(dialog).findByText('Choose a project')).toBeVisible();
    // The catalog's copies of its icon and poster.
    expect(dialog.querySelectorAll(`img[src="${PICTURE}"]`)).toHaveLength(2);
    fireEvent.click(within(dialog).getByRole('button', { name: 'This one' }));
    expect(await within(dialog).findByText('Adding')).toBeVisible();
    expect(named('mods_choose', calls)[0]?.args).toEqual({
      request: request.id,
      source: 'modrinth',
      id: 'AANobbMI',
    });
  });

  it('shows Modrinth vs CurseForge rules, switches CTA for names, and lets players retry with a link', async () => {
    const failed: ModsImportRequest = {
      id: '00000000-0000-4000-8000-000000000097',
      input: 'Pawbound Companions (Borya)',
      state: 'failed',
      error: 'nothing_found',
      projectId: null,
      candidates: [],
      created: 1,
      finished: 2,
    };
    setup({ mods_import: () => failed });
    await screen.findByLabelText('Search');
    await fromCatalogMenu('Add to the catalog');
    const dialog = screen.getByRole('dialog', { name: 'Add to the catalog' });
    expect(within(dialog).getByText('By name or link')).toBeVisible();
    expect(within(dialog).getByText('Link to the project page only')).toBeVisible();
    expect(within(dialog).getByText('curseforge.com/minecraft/mc-mods/…')).toBeVisible();

    const input = within(dialog).getByLabelText('Link or name');
    expect(within(dialog).getByRole('button', { name: 'Add' })).toBeDisabled();

    fireEvent.change(input, { target: { value: 'Pawbound Companions (Borya)' } });
    const searchBtn = within(dialog).getByRole('button', { name: 'Search on Modrinth' });
    expect(searchBtn).toBeEnabled();

    fireEvent.change(input, {
      target: { value: 'https://www.curseforge.com/minecraft/mc-mods/pawbound-companions' },
    });
    expect(within(dialog).getByRole('button', { name: 'Add' })).toBeEnabled();

    fireEvent.change(input, { target: { value: 'Pawbound Companions (Borya)' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Search on Modrinth' }));
    expect(
      await within(dialog).findByText(/Nothing found on Modrinth with that name/i),
    ).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Paste a link' }));
    expect(within(dialog).getByLabelText('Link or name')).toHaveValue('');
  });

  it('waits for a request with a spinner, then says the dialog can be closed', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const request: ModsImportRequest = {
        id: '00000000-0000-4000-8000-000000000098',
        input: 'https://modrinth.com/mod/sodium',
        state: 'importing',
        error: null,
        projectId: null,
        candidates: [],
        created: 1,
        finished: null,
      };
      const calls = setup({ mods_import: () => request, mods_import_state: () => request });
      fireEvent.change(await screen.findByLabelText('Search'), {
        target: { value: request.input },
      });
      await fromCatalogMenu('Add to the catalog');
      const dialog = screen.getByRole('dialog', { name: 'Add to the catalog' });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Add' }));
      expect(await within(dialog).findByText('Adding')).toBeVisible();
      expect(within(dialog).getByText('Adding to the catalog…')).toBeVisible();
      expect(within(dialog).queryByText(/You can close this/)).toBeNull();
      expect(within(dialog).queryByText(/Your request will/)).toBeNull();
      // Asked about every second while the dialog waits.
      await vi.advanceTimersByTimeAsync(3000);
      expect(named('mods_import_state', calls).length).toBeGreaterThanOrEqual(2);

      await vi.advanceTimersByTimeAsync(PATIENCE_MS);
      expect(await within(dialog).findByText(/You can close this/)).toBeVisible();
      expect(within(dialog).queryByText('Adding to the catalog…')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  const shareCheck = (over: Record<string, unknown> = {}) => ({
    check: {
      linked: 3,
      linkedPaths: ['mods/sodium.jar'],
      own: [],
      bundled: 2,
      bytes: 2048,
      missing: [],
      refused: [],
      tooBig: [],
      published: null,
    },
    pack: null,
    code: null,
    who: null,
    nextForAll: '1.0.0',
    nextForCode: '1.0.0',
    name: 'Modded',
    ...over,
  });
  const shareScreen = {
    instance_saves: () => ({ worlds: [], total: 0, quickPlay: true, sync: {} }),
    mods_share_changes: () => null,
    mods_share_looks: () => [],
  };

  it('shares an installation with everyone from its menu, on the "Share" screen', async () => {
    const calls = setup(
      {
        ...shareScreen,
        mods_publish_check: () => shareCheck(),
        mods_publish: () => ({
          outcome: 'published',
          projectId: PROJECT,
          slug: 'modded',
          versionId: VERSION,
          code: null,
        }),
      },
      'installed',
      fabric.id,
      [fabric],
      true,
    );
    await fromContentMenu('Share');
    expect(await screen.findByRole('heading', { name: 'Share a modpack' })).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Everyone in the catalog' }));
    const go = screen.getByRole('button', { name: 'Share' });
    await waitFor(() => {
      expect(go).toBeEnabled();
    });
    fireEvent.click(go);
    expect(await screen.findByText('Your pack is in the catalog!')).toBeVisible();
    const sent = named('mods_publish', calls)[0]?.args.payload as Record<string, unknown>;
    expect(sent.who).toBe('all');
    expect((sent.form as Record<string, unknown>).title).toBe(fabric.displayName);
    // Back on the list.
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(
      await screen.findByRole('button', { name: 'More actions for installed files' }),
    ).toBeVisible();
  });

  it('updates a pack shared before, hides it from its menu, and says what the catalog held back', async () => {
    const pack = {
      id: PROJECT,
      slug: 'modded',
      title: 'My pack',
      status: 'ready',
      versions: 2,
      latest: '1.1',
    };
    const calls = setup(
      {
        ...shareScreen,
        mods_publish_check: () => shareCheck({ pack, who: 'all', nextForAll: '1.2' }),
        mods_pack_hidden: () => 'hidden',
        mods_publish: () => ({ outcome: 'refused', code: 'held', paths: ['mods/sodium.jar'] }),
      },
      'installed',
      fabric.id,
      [fabric],
      true,
    );
    await fromContentMenu('Share');
    expect(await screen.findByRole('heading', { name: 'Update a modpack' })).toBeVisible();
    expect(screen.getByText('My pack')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(
      within(screen.getByRole('menu')).getByRole('menuitem', { name: 'Hide from the catalog' }),
    );
    expect(await screen.findByText('Hidden')).toBeVisible();
    expect(named('mods_pack_hidden', calls)[0]?.args).toEqual({ project: PROJECT, hidden: true });
    const go = screen.getByRole('button', { name: 'Update for everyone' });
    await waitFor(() => {
      expect(go).toBeEnabled();
    });
    fireEvent.click(go);
    expect(await screen.findByText(/safety check is still looking/)).toBeVisible();
    const sent = named('mods_publish', calls)[0]?.args.payload as Record<string, unknown>;
    expect(sent.asNew).toBe(false);
    expect((sent.form as Record<string, unknown>).version).toBe('1.2');
  });

  it('reports a player’s pack to the catalog’s owner', async () => {
    const calls = setup({
      mods_project: () => ({ ...project, sources: [{ source: 'own', url: null }] }),
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    // Marked as made by a player, not one of a catalog's projects.
    expect(within(article).getByText('Made by a player')).toBeVisible();
    fireEvent.click(within(article).getByRole('button', { name: 'Report' }));
    const form = within(article).getByRole('form', { name: 'Report' });
    fireEvent.change(within(form).getByLabelText('Reason'), { target: { value: 'stolen' } });
    fireEvent.change(within(form).getByLabelText('What’s wrong? (optional)'), {
      target: { value: 'Copied from another pack' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Send report' }));
    expect(await within(article).findByText(/Thanks\. The catalog’s owner/)).toBeVisible();
    expect(named('mods_report', calls)[0]?.args).toEqual({
      project: PROJECT,
      reason: 'stolen',
      text: 'Copied from another pack',
    });
  });

  it('offers no report for projects from other sites', async () => {
    setup();
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    expect(within(article).queryByRole('button', { name: 'Report' })).toBeNull();
    expect(within(article).queryByText('Made by a player')).toBeNull();
  });

  it('offers to sign in when the launcher account is needed', async () => {
    setup(
      {
        mods_imports: () => {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw {
            code: 'AUTH_REAUTH_REQUIRED',
            message: 'Sign in to your launcher account to add to the catalog.',
          };
        },
      },
      'mine',
    );
    expect(
      await screen.findByText('Sign in to your launcher account to add to the catalog.'),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Sign in' })).toBeVisible();
  });

  describe('modpacks', () => {
    afterEach(() => {
      vi.restoreAllMocks();
    });

    const packProject: ModsProject = { ...project, kind: 'modpack', slug: 'pack', title: 'Pack' };
    const packVersion: ModsVersion = {
      ...version,
      number: '1.0',
      name: 'Pack 1.0',
      files: [
        {
          name: 'pack-1.0.mrpack',
          size: 2048,
          sha256: null,
          primary: true,
          url: null,
          held: false,
          checked: false,
        },
      ],
    };
    const ready: ModsPack = {
      state: 'ready',
      error: null,
      game: '1.20.1',
      loader: { kind: 'forge', version: '47.2.0' },
      kept: 2,
      total: 2,
      skipped: 1,
      mods: 2,
      totalBytes: 4096,
      approval: null,
    };
    const answers = (pack: (args: Record<string, unknown>) => ModsPack) => ({
      mods_project: () => packProject,
      mods_versions: () => [packVersion],
      mods_pack: pack,
      mods_enqueue_pack_install: () => ({
        instance: instanceFixture({ displayName: 'Pack 1.0' }),
        operation: { operationId: 'op-pack', queued: false },
      }),
      mods_queue_preparing_pack: () => ({
        id: 'prep-1',
        version: VERSION,
        title: 'Pack',
        displayName: 'My preparing pack',
        kept: 0,
        total: 0,
        state: 'preparing',
        error: null,
      }),
    });

    /** The catalog as it answers a phone: one pack of each fit, `light` in two pages. */
    const onPhones = (query: Record<string, unknown>): ModsSearchPage => {
      const hit = (n: number, title: string, mods: number, packFit: ModsHit['packFit']) => ({
        ...(page.hits[0] as ModsHit),
        id: `00000000-0000-4000-8000-0000000001${String(10 + n)}`,
        kind: 'modpack' as const,
        slug: `p${String(n)}`,
        title,
        mods,
        packFit: packFit ?? null,
      });
      const all = [
        hit(0, 'Huge', 493, 'computer'),
        hit(1, 'Big', 120, 'heavy'),
        hit(2, 'Small', 24, 'light'),
        hit(3, 'Tiny', 1, 'light'),
      ].filter((h) => query.fit === undefined || h.packFit === query.fit);
      const from = query.offset as number;
      return { total: all.length, hits: all.slice(from, from + 1) };
    };

    it('starts on a phone with the packs that suit it, the rest one switch away', async () => {
      vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(
        'Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36',
      );
      const calls = setup(
        {
          ...answers(() => ready),
          mods_search: (args) => onPhones(args.query as Record<string, unknown>),
        },
        'modpack',
        null,
      );
      const light = await screen.findByRole('region', { name: 'Light' });
      expect(await within(light).findByText('Small')).toBeVisible();
      expect(within(light).getByText('24 mods')).toBeVisible();
      expect(within(light).queryByText('Fabric')).toBeNull();
      expect(screen.queryByText('Big')).toBeNull();
      fireEvent.click(screen.getByRole('radio', { name: 'Heavy' }));
      expect(await screen.findByText('120 mods')).toBeVisible();
      expect(screen.queryByText('Small')).toBeNull();
      fireEvent.click(screen.getByRole('radio', { name: 'For a computer' }));
      const computer = await screen.findByRole('region', { name: 'For a computer' });
      expect(await within(computer).findByText('Huge')).toBeVisible();

      // Back from a pack's page the same packs are on screen.
      fireEvent.click(within(computer).getByRole('button', { name: /^Huge/ }));
      fireEvent.click(await screen.findByRole('button', { name: 'Back to results' }));
      expect(await screen.findByRole('radio', { name: 'For a computer' })).toBeChecked();
      expect(screen.getByText('Huge')).toBeVisible();

      // A search lists them all, each with its label.
      fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'pack' } });
      fireEvent.submit(screen.getByRole('search'));
      await waitFor(() => {
        expect(screen.queryByRole('radio', { name: 'Heavy' })).toBeNull();
      });
      const last = named('mods_search', calls).at(-1)?.args.query as Record<string, unknown>;
      expect(last).toMatchObject({ text: 'pack' });
      expect(last.fit).toBeUndefined();
    });

    it('grows the phone’s packs as the end of the list nears, without a button', async () => {
      vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(
        'Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36',
      );
      vi.stubGlobal(
        'IntersectionObserver',
        class {
          constructor(private readonly told: (entries: { isIntersecting: boolean }[]) => void) {}
          observe() {
            this.told([{ isIntersecting: true }]);
          }
          unobserve() {}
          disconnect() {}
        },
      );
      try {
        setup(
          { mods_search: (args) => onPhones(args.query as Record<string, unknown>) },
          'modpack',
          null,
        );
        expect(await screen.findByText('Small')).toBeVisible();
        expect(await screen.findByText('Tiny')).toBeVisible();
        expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull();
      } finally {
        vi.unstubAllGlobals();
      }
    });

    it('says so on a phone when no pack suits it', async () => {
      vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(
        'Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36',
      );
      setup({ mods_search: () => ({ total: 0, hits: [] }) }, 'modpack', null);
      expect(await screen.findByText('No modpacks here yet.')).toBeVisible();
      expect(screen.getByRole('radio', { name: 'Heavy' })).toBeVisible();
    });

    it('asks a computer’s catalog for no fit', async () => {
      const calls = setup({}, 'modpack', null);
      expect(await screen.findByRole('heading', { name: 'All modpacks' })).toBeVisible();
      for (const call of named('mods_search', calls))
        expect((call.args.query as Record<string, unknown>).fit).toBeUndefined();
      expect(screen.queryByRole('region', { name: 'Heavy' })).toBeNull();
    });

    it('offers to keep a pack too big for the phone for the computer', async () => {
      const calls = setup(
        {
          ...answers(() => ready),
          mods_project: () => ({
            ...packProject,
            packNeeds: {
              mods: 493,
              fit: 'computer',
              needsMib: 8192,
              getsMib: 2048,
              short: false,
            },
          }),
        },
        'modpack',
        null,
      );
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: 'Pack' });
      expect(
        await screen.findByText(/has 493 mods\. It needs about 8 GB.* gets about 2 GB/),
      ).toBeVisible();
      expect(within(article).getByRole('button', { name: 'Save for the computer' })).toBeVisible();
      fireEvent.click(await within(article).findByRole('button', { name: 'Install anyway' }));
      expect(await screen.findByRole('dialog', { name: 'Install Pack' })).toBeVisible();
      expect(named('mods_pack', calls).length).toBeGreaterThan(0);
    });

    it('warns on a computer with far too little memory for a pack, and still installs it', async () => {
      setup(
        {
          ...answers(() => ready),
          mods_project: () => ({
            ...packProject,
            title: 'DeceasedCraft - Modern Zombie Apocalypse',
            packNeeds: { mods: 436, fit: null, needsMib: 8192, getsMib: 4096, short: true },
          }),
        },
        'modpack',
        null,
      );
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: /^DeceasedCraft/ });
      expect(
        await within(article).findByText(/needs about 8 GB.*computer the game gets about 4 GB/),
      ).toBeVisible();
      expect(within(article).queryByRole('button', { name: 'Save for the computer' })).toBeNull();
      fireEvent.click(
        await within(article).findByRole('button', { name: 'Install \u20681.0\u2069' }),
      );
      expect(await screen.findByRole('dialog', { name: /^Install DeceasedCraft/ })).toBeVisible();
    });

    it('offers a CurseForge modpack (a zip) for install too', async () => {
      setup(
        {
          ...answers(() => ready),
          mods_versions: () => [
            {
              ...packVersion,
              files: [{ name: 'ATM-1.0.zip', size: 2048, sha256: null, primary: true, url: null }],
            },
          ],
        },
        'modpack',
      );
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: 'Pack' });
      fireEvent.click(
        await within(article).findByRole('button', { name: 'Install \u20681.0\u2069' }),
      );
      expect(await screen.findByRole('dialog', { name: 'Install Pack' })).toBeVisible();
    });

    it('queues a modpack installation in the background and closes the dialog', async () => {
      const calls = setup(
        answers(() => ready),
        'modpack',
      );
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: 'Pack' });
      expect(within(article).getByText(/A modpack installs as a new/)).toBeVisible();
      // Versions are not filtered by the chosen installation.
      await waitFor(() => {
        expect(named('mods_versions_page', calls).length).toBeGreaterThan(1);
      });
      for (const call of named('mods_versions_page', calls)) {
        expect(call.args.query).toMatchObject({ game: null, loader: null });
      }
      fireEvent.click(
        await within(article).findByRole('button', { name: 'Install \u20681.0\u2069' }),
      );
      const dialog = await screen.findByRole('dialog', { name: 'Install Pack' });
      expect(await within(dialog).findByText(/Forge 47.2.0/)).toBeVisible();
      expect(within(dialog).getByText(/2 mods/)).toBeVisible();
      expect(within(dialog).getByText(/1 file will be skipped/)).toBeVisible();
      expect(named('mods_pack', calls)[0]?.args).toEqual({ version: VERSION, prepare: true });
      const name = within(dialog).getByLabelText('Installation name');
      expect(name).toHaveValue('Pack 1.0');
      fireEvent.change(name, { target: { value: '   ' } });
      expect(within(dialog).getByRole('button', { name: 'Install' })).toBeDisabled();
      fireEvent.change(name, { target: { value: 'My pack' } });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Install' }));
      await waitFor(() => {
        expect(screen.queryByRole('dialog', { name: 'Install Pack' })).toBeNull();
      });
      const enqueued = named('mods_enqueue_pack_install', calls)[0]?.args.request as {
        payload: Record<string, unknown>;
      };
      expect(enqueued.payload).toEqual({
        displayName: 'My pack',
        version: VERSION,
        update: false,
      });
    });

    it('allows queueing a preparing modpack into background Downloads', async () => {
      const preparing: ModsPack = { ...ready, state: 'working', kept: 5, total: 100 };
      const calls = setup(
        answers(() => preparing),
        'modpack',
      );
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: 'Pack' });
      fireEvent.click(
        await within(article).findByRole('button', { name: 'Install \u20681.0\u2069' }),
      );
      const dialog = await screen.findByRole('dialog', { name: 'Install Pack' });
      const name = await within(dialog).findByLabelText('Installation name');
      fireEvent.change(name, { target: { value: 'My preparing pack' } });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Install in background' }));
      await waitFor(() => {
        expect(screen.queryByRole('dialog', { name: 'Install Pack' })).toBeNull();
      });
      const queued = named('mods_queue_preparing_pack', calls)[0]?.args.request as {
        payload: Record<string, unknown>;
      };
      expect(queued.payload).toEqual({
        version: VERSION,
        title: 'Pack',
        displayName: 'My preparing pack',
      });
    });

    it('queues a modpack update in the background and closes the dialog', async () => {
      const NEWER = '00000000-0000-4000-8000-000000000011';
      const newer: ModsVersion = {
        ...packVersion,
        id: NEWER,
        number: '1.1',
        files: [
          {
            name: 'pack-1.1.mrpack',
            size: 2048,
            sha256: null,
            primary: true,
            url: null,
            held: false,
            checked: false,
          },
        ],
      };
      const calls = setup(
        {
          ...answers(() => ready),
          mods_pack_newest: () => ({ state: 'newer', version: newer }),
          mods_content: () => ({
            ...content,
            items: content.items.map((i, n) => ({ ...i, fromPack: n === 0 })),
            pack: {
              projectId: PROJECT,
              versionId: VERSION,
              title: 'Pack',
              versionNumber: '1.0',
              icon: null,
              share: null,
            },
          }),
          // The pack's own file is updated with the pack, not alone.
          mods_updates: () => [
            {
              path: 'mods/sodium.jar',
              projectId: PROJECT,
              fromVersionId: VERSION,
              toVersionId: NEWER,
              toNumber: '0.6.1',
            },
          ],
          mods_enqueue_pack_install: () => ({
            instance: fabric,
            operation: { operationId: 'op-upd', queued: false },
          }),
        },
        'installed',
      );
      expect(
        await screen.findByText('Installed from the modpack \u2068Pack\u2069 \u20681.0\u2069'),
      ).toBeVisible();
      expect(screen.getByText('From the modpack')).toBeVisible();
      fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
      fireEvent.click(
        await screen.findByRole('button', { name: 'Update the modpack to \u20681.1\u2069' }),
      );
      expect(screen.queryByText('Update: \u20680.6.1\u2069')).toBeNull();
      // The modpack's offer is said once, and nothing claims the rest is up to date.
      expect(
        screen.getByText('A new version of the modpack is available: \u20681.1\u2069.'),
      ).toBeVisible();
      expect(screen.queryByText(/up to date/)).toBeNull();
      expect(named('mods_pack_newest', calls)[0]?.args).toEqual({ instanceId: fabric.id });
      const dialog = await screen.findByRole('dialog', { name: 'Update Pack' });
      expect(await within(dialog).findByText(/Before updating, the launcher will/)).toBeVisible();
      expect(within(dialog).queryByLabelText('Installation name')).toBeNull();
      fireEvent.click(within(dialog).getByRole('button', { name: 'Update' }));
      await waitFor(() => {
        expect(screen.queryByRole('dialog', { name: 'Update Pack' })).toBeNull();
      });
      const update = named('mods_enqueue_pack_install', calls)[0]?.args.request as {
        payload: Record<string, unknown>;
      };
      expect(update.payload).toEqual({
        instanceId: fabric.id,
        version: NEWER,
        update: true,
        launchAfter: false,
      });
    });

    it('asks for the code of a pack installed by one, and takes only its own', async () => {
      const roomPack = {
        projectId: PROJECT,
        versionId: VERSION,
        title: 'Room',
        versionNumber: '1762500000',
        icon: null,
        share: null as string | null,
      };
      let newest: () => unknown = () => ({ state: 'needsCode' });
      const calls = setup(
        {
          mods_content: () => ({ ...content, pack: roomPack }),
          mods_pack_newest: () => newest(),
          mods_pack_code: (args) =>
            args.code === 'K7QM3XRP'
              ? { ...roomPack, share: 'K7QM-3XRP' }
              : // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- mirrors the IPC error envelope
                Promise.reject({
                  code: 'invalid_input',
                  message:
                    'This code is for a different pack, not the one this installation was made from.',
                }),
        },
        'installed',
      );
      fireEvent.click(await screen.findByRole('button', { name: 'Enter the code' }));
      expect(screen.getByText(/This modpack isn’t shown in the catalog/)).toBeVisible();
      const dialog = await screen.findByRole('dialog', { name: 'Code for Room' });
      const field = within(dialog).getByLabelText('Code');
      const save = within(dialog).getByRole('button', { name: 'Save the code' });
      fireEvent.change(field, { target: { value: 'junk' } });
      expect(save).toBeDisabled();
      fireEvent.change(field, { target: { value: 'abcd-efgh' } });
      fireEvent.click(save);
      expect(await within(dialog).findByText(/is for a different pack/)).toBeVisible();
      newest = () => ({ state: 'latest' });
      fireEvent.change(field, { target: { value: 'k7qm-3xrp' } });
      fireEvent.click(save);
      expect(await within(dialog).findByText(/Code saved\. The modpack will now/)).toBeVisible();
      expect(named('mods_pack_code', calls).map((c) => c.args)).toEqual([
        { instanceId: fabric.id, code: 'ABCDEFGH' },
        { instanceId: fabric.id, code: 'K7QM3XRP' },
      ]);
      fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
      expect(
        await screen.findByText(
          'Installed from the modpack \u2068Room\u2069 with the code \u2068K7QM-3XRP\u2069',
        ),
      ).toBeVisible();
      // A room pack has no page in the catalog to open.
      expect(screen.queryByRole('button', { name: 'Enter the code' })).toBeNull();
      expect(named('mods_versions', calls)).toHaveLength(0);
    });

    it('never says a pack is the newest when the check could not tell', async () => {
      let newest: () => unknown = () => Promise.reject(new Error('offline'));
      setup(
        {
          mods_content: () => ({
            ...content,
            pack: {
              projectId: PROJECT,
              versionId: VERSION,
              title: 'Room',
              versionNumber: '1762500000',
              icon: null,
              share: 'K7QM-3XRP',
            },
          }),
          mods_pack_newest: () => newest(),
          mods_updates: () => [],
        },
        'installed',
      );
      fireEvent.click(await screen.findByRole('button', { name: 'Check for updates' }));
      expect(
        await screen.findByText(/Couldn’t check for a new version of the modpack/),
      ).toBeVisible();
      expect(screen.queryByText(/latest version of the modpack/)).toBeNull();
      // The owner took the code back: the pack stays, and says so.
      newest = () => ({ state: 'revoked' });
      fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
      expect(await screen.findByText('Code revoked')).toBeVisible();
      expect(screen.getByText(/The modpack still works, but/)).toBeVisible();
      expect(screen.queryByRole('button', { name: 'Update the modpack' })).toBeNull();
    });

    it('keeps «Update without asking» for a pack by its code', async () => {
      const roomPack = {
        projectId: PROJECT,
        versionId: VERSION,
        title: 'Room',
        versionNumber: '1762500000',
        icon: null,
        share: 'K7QM-3XRP',
        autoUpdate: false,
        unfollowed: false,
      };
      const calls = setup(
        {
          mods_content: () => ({ ...content, pack: roomPack }),
          mods_pack_newest: () => ({ state: 'latest' }),
          mods_pack_answer: () => ({ ...roomPack, autoUpdate: true }),
        },
        'installed',
      );
      const box = await screen.findByRole('checkbox', { name: 'Always update without asking' });
      expect(box).not.toBeChecked();
      fireEvent.click(box);
      await waitFor(() => {
        expect(box).toBeChecked();
      });
      expect(named('mods_pack_answer', calls)[0]?.args).toEqual({
        payload: { instanceId: fabric.id, auto: true },
      });
    });

    it('stops a pack’s updates by its code with «Do not get updates»', async () => {
      const roomPack = {
        projectId: PROJECT,
        versionId: VERSION,
        title: 'Room',
        versionNumber: '1762500000',
        icon: null,
        share: 'K7QM-3XRP',
        autoUpdate: false,
        unfollowed: false,
      };
      const calls = setup(
        {
          mods_content: () => ({ ...content, pack: roomPack }),
          mods_pack_newest: () => ({ state: 'latest' }),
          mods_pack_answer: () => ({ ...roomPack, unfollowed: true }),
        },
        'installed',
      );
      const box = await screen.findByRole('checkbox', { name: 'Stop getting updates' });
      expect(box).not.toBeChecked();
      fireEvent.click(box);
      await waitFor(() => {
        expect(box).toBeChecked();
      });
      expect(named('mods_pack_answer', calls)[0]?.args).toEqual({
        payload: { instanceId: fabric.id, auto: false, unfollowed: true },
      });
      // Without updates, there is nothing to put in without asking.
      expect(screen.queryByRole('checkbox', { name: 'Always update without asking' })).toBeNull();
    });

    it('saves an installation as a modpack', async () => {
      const calls = setup(
        {
          mods_export_pack: () => ({
            saved: true,
            fileName: 'Modded.mrpack',
            report: { linked: 3, bundled: 2, bytes: 2048 },
          }),
        },
        'installed',
      );
      await fromContentMenu('Save as a modpack');
      const dialog = await screen.findByRole('dialog', { name: 'Save as a modpack' });
      expect(
        within(dialog).getByRole('radio', { name: 'Modrinth, Prism and others' }),
      ).toBeChecked();
      fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Include worlds' }));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Choose where to save' }));
      expect(await within(dialog).findByText(/Saved Modded.mrpack/)).toBeVisible();
      expect(within(dialog).getByText(/Links to Modrinth: 3; files inside: 2/)).toBeVisible();
      expect(named('mods_export_pack', calls)[0]?.args).toEqual({
        payload: {
          instanceId: fabric.id,
          choice: { worlds: true, options: false },
          title: 'Save as a modpack',
          share: false,
          format: 'mrpack',
        },
      });
    });

    it('saves an installation for the CurseForge app', async () => {
      const calls = setup(
        {
          mods_export_pack: () => ({
            saved: true,
            fileName: 'Modded.zip',
            format: 'curseforge',
            report: { linked: 3, bundled: 2, bytes: 2048 },
          }),
        },
        'installed',
      );
      await fromContentMenu('Save as a modpack');
      const dialog = await screen.findByRole('dialog', { name: 'Save as a modpack' });
      fireEvent.click(within(dialog).getByRole('radio', { name: 'CurseForge app' }));
      expect(within(dialog).getByText(/Your friend opens the file in CurseForge/)).toBeVisible();
      fireEvent.click(within(dialog).getByRole('button', { name: 'Choose where to save' }));
      expect(await within(dialog).findByText(/Saved Modded.zip/)).toBeVisible();
      expect(within(dialog).getByText(/Mods from CurseForge: 3; files inside: 2/)).toBeVisible();
      expect(named('mods_export_pack', calls)[0]?.args).toEqual({
        payload: {
          instanceId: fabric.id,
          choice: { worlds: false, options: false },
          title: 'Save as a modpack',
          share: false,
          format: 'curseforge',
        },
      });
    });

    it('says why the catalog could not prepare a modpack', async () => {
      setup(
        answers(() => ({ ...ready, state: 'failed', error: 'unsupported_host' })),
        'modpack',
      );
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: 'Pack' });
      fireEvent.click(
        await within(article).findByRole('button', { name: 'Install \u20681.0\u2069' }),
      );
      const dialog = await screen.findByRole('dialog');
      expect(
        await within(dialog).findByText(/from a site the catalog doesn’t download/),
      ).toBeVisible();
      expect(within(dialog).queryByRole('button', { name: 'Install' })).toBeNull();
    });
  });
});

/** A page of `count` projects numbered from `from`. */
function hits(from: number, count: number, total: number): ModsSearchPage {
  const first = page.hits[0];
  if (first === undefined) throw new Error('the fixture changed');
  return {
    total,
    hits: Array.from({ length: count }, (_, i): ModsHit => ({
      ...first,
      id: `p-${String(from + i)}`,
      slug: `p-${String(from + i)}`,
      title: `Project ${String(from + i)}`,
    })),
  };
}

const collection = (patch: Partial<ModsCollection>): ModsCollection => ({
  id: 'popular-week',
  preset: true,
  titles: {},
  notes: {},
  game: null,
  loader: null,
  query: { sort: 'trending', since: null, source: null, collection: null },
  count: 20,
  icons: [PICTURE, PICTURE.replace('aaa', 'aab'), PICTURE.replace('aaa', 'aac')],
  names: ['Alpha', 'Beta'],
  ...patch,
});

describe('Catalog', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    window.localStorage.clear();
  });

  it('lists the categories with icons and counts, and narrows by several at once', async () => {
    const calls = setup({
      mods_categories: () => [
        { id: 'mod.optimization', count: 41 },
        { id: 'mod.utility', count: 63 },
        { id: 'mod.fun', count: 0 },
        // Junk the panel leaves out.
        { id: 'resourcepack.fonts', count: 5 },
        { id: '<script>', count: 1 },
        { id: 'mod.magic', count: -1 },
        { id: 'mod.food', count: Number.NaN },
        { id: 'mod.storage', count: '7' },
        null,
      ],
    });
    const panel = await screen.findByRole('complementary', { name: 'Categories' });
    // Before the results in the focus order, as it is drawn beside or above them.
    expect(
      panel.compareDocumentPosition(screen.getByRole('tabpanel')) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    const rows = within(panel).getAllByRole('button');
    // "All categories" first, then the kind's list in its order.
    expect(rows.map((row) => row.textContent)).toEqual([
      'Categories',
      'All categories1',
      'Performance41',
      'Utility & QoL63',
      'Maps & info',
      'Libraries',
      'Technology',
      'Magic',
      'Adventure & RPG',
      'World generation',
      'Mobs & creatures',
      'Equipment & weapons',
      'Decoration & building',
      'Food & cooking',
      'Storage',
      'Transport',
      'Game mechanics',
      'Server & admin',
      'Social & streaming',
      'Mod add-ons',
      'Minigames & fun0',
    ]);
    expect(within(panel).getByRole('button', { name: /^All categories/ })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    // Nothing to find there.
    expect(within(panel).getByRole('button', { name: /^Minigames & fun/ })).toBeDisabled();
    expect(named('mods_categories', calls)[0]?.args.query).toMatchObject({
      kind: 'mod',
      game: '1.21.1',
      loader: 'fabric',
      categories: [],
    });

    fireEvent.click(within(panel).getByRole('button', { name: /^Performance/ }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({
      categories: ['mod.optimization'],
      offset: 0,
    });
    fireEvent.click(within(panel).getByRole('button', { name: /^Utility/ }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(3);
    });
    expect(named('mods_search', calls)[2]?.args.query).toMatchObject({
      categories: ['mod.optimization', 'mod.utility'],
    });
    // The counts are for the search without its categories: not asked again.
    expect(named('mods_categories', calls)).toHaveLength(1);
    expect(screen.getByRole('heading', { name: '2 categories' })).toBeVisible();

    const chosen = screen.getByRole('group', { name: 'Active filters' });
    fireEvent.click(within(chosen).getByRole('button', { name: 'Remove “Performance”' }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(4);
    });
    expect(named('mods_search', calls)[3]?.args.query).toMatchObject({
      categories: ['mod.utility'],
    });
    expect(screen.getByRole('heading', { name: 'Utility & QoL' })).toHaveFocus();
    fireEvent.click(within(chosen).getByRole('button', { name: 'Reset' }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(5);
    });
    expect(named('mods_search', calls)[4]?.args.query).not.toHaveProperty('categories');
    expect(screen.queryByRole('group', { name: 'Active filters' })).toBeNull();
  });

  it('shows what a search understood, follows the words and takes a piece back', async () => {
    const calls = setup({
      mods_search: (args) => {
        const { text } = args.query as { text: string };
        if (!text.includes('furniture')) return page;
        return {
          ...page,
          understood: {
            any: false,
            parts: [
              { what: 'kind', id: 'mod', text: 'Mod', typed: 'mod', out: false },
              { what: 'word', id: 'furniture', text: 'Furniture', typed: 'furniture', out: false },
              ...(text.includes('quilt')
                ? [{ what: 'loader', id: 'quilt', text: 'quilt', typed: 'quilt', out: true }]
                : []),
            ],
          },
        };
      },
    });
    await screen.findByText('Sodium');
    const box = screen.getByRole('searchbox', { name: 'Search' });
    const sort = screen.getByRole('combobox', { name: 'Sort by' });
    expect(sort).toHaveValue('downloads');
    // No press of the button: the list follows the words, the best match first.
    fireEvent.change(box, { target: { value: 'furniture mod quilt' } });
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({
      text: 'furniture mod quilt',
      sort: 'relevance',
    });
    expect(sort).toHaveValue('relevance');
    const chips = await screen.findByRole('group', { name: 'Active filters' });
    // The kind is the tab's own, and what was left out is said in words.
    expect(chips).toHaveTextContent(/^Furniture$/);
    expect(screen.getByText(/found without .*Quilt/)).toBeVisible();

    fireEvent.click(within(chips).getByRole('button', { name: 'Remove “Furniture”' }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(3);
    });
    expect(box).toHaveValue('mod quilt');
    expect(box).toHaveFocus();
    expect(screen.queryByRole('group', { name: 'Active filters' })).toBeNull();
    // Without words the list is by popularity again.
    fireEvent.change(box, { target: { value: '' } });
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(4);
    });
    expect(named('mods_search', calls)[3]?.args.query).toMatchObject({ sort: 'downloads' });
  });

  it('keeps the order the player picked while the words change', async () => {
    const calls = setup();
    await screen.findByText('Sodium');
    fireEvent.change(screen.getByRole('combobox', { name: 'Sort by' }), {
      target: { value: 'new' },
    });
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search' }), {
      target: { value: 'sodium' },
    });
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(3);
    });
    expect(named('mods_search', calls)[2]?.args.query).toMatchObject({
      text: 'sodium',
      sort: 'new',
    });
  });

  it('takes eight categories at most', async () => {
    const calls = setup();
    const panel = await screen.findByRole('complementary', { name: 'Categories' });
    const rows = within(panel)
      .getAllByRole('button')
      .filter((row) => row.getAttribute('aria-pressed') !== null)
      .slice(1);
    for (const [index, row] of rows.slice(0, 8).entries()) {
      fireEvent.click(row);
      await waitFor(() => {
        expect(named('mods_search', calls)).toHaveLength(index + 2);
      });
    }
    expect(rows[8]).toBeDisabled();
    expect(rows[7]).toBeEnabled();
    expect(within(panel).getByRole('status')).toHaveTextContent(
      'You can pick up to 8 categories at a time.',
    );
    const last = named('mods_search', calls).at(-1)?.args.query as { categories: string[] };
    expect(last.categories).toHaveLength(8);
  });

  it('draws the screen when the catalog sends no counts, collections or requests', async () => {
    // The defaults answer null to these.
    const calls = setup();
    expect(await screen.findByText('Sodium')).toBeVisible();
    await waitFor(() => {
      expect(named('mods_collections', calls)).toHaveLength(1);
    });
    expect(screen.queryByRole('region', { name: 'Collections' })).toBeNull();
    expect(screen.getByRole('button', { name: /^Performance$/ })).toBeEnabled();
    // No request waits: Mine shows without a count.
    expect(screen.getByRole('button', { name: 'Mine' })).toBeVisible();
    expect(named('mods_search', calls)).toHaveLength(1);
  });

  it('counts the requests still on their way beside Mine', async () => {
    const request = (state: ModsImportRequest['state']): ModsImportRequest => ({
      id: state,
      input: 'x',
      state,
      error: null,
      projectId: null,
      candidates: [],
      created: 0,
      finished: null,
    });
    const base = snapshotFixture({ instances: [fabric] });
    const signedSnapshot = {
      ...base,
      account: {
        ...base.account,
        launcherAccount: { ...base.account.launcherAccount, id: 'acct-1', nick: 'Alex' },
      },
    };
    mockIPC((cmd) => {
      if (cmd === 'mods_imports')
        return [request('queued'), request('importing'), request('ready')];
      if (cmd === 'mods_search') return page;
      if (cmd === 'mods_content') return content;
      if (cmd === 'mods_updates' || cmd === 'mods_identify' || cmd === 'mods_harmful') return [];
      if (cmd === 'plugin:event|listen') return 1;
      return null;
    });
    function SignedHarness() {
      const [section, setSection] = useState<ModsSection>('mod');
      const [inst, setInst] = useState<string | null>(fabric.id);
      return (
        <ModsView
          snapshot={signedSnapshot}
          instanceId={inst}
          section={section}
          onSection={setSection}
          onInstance={setInst}
        />
      );
    }
    render(<SignedHarness />);
    expect(
      await screen.findByRole('button', { name: 'Mine 2 requests are waiting' }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /^Mine/ }));
    expect(await screen.findByRole('region', { name: 'Mine' })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'My requests' })).toBeVisible();
    expect(screen.getByRole('button', { name: /^Mine/ })).toHaveAttribute('aria-pressed', 'true');
  });

  it('skips mods_imports on mount when signed out of launcher account', async () => {
    const calls = setup({});
    expect(await screen.findByRole('button', { name: 'Sodium' })).toBeVisible();
    expect(named('mods_imports', calls)).toHaveLength(0);
  });

  it('reuses cached collections within the freshness window and refreshes once stale', async () => {
    let now = 1_000_000;
    const clock = vi.spyOn(Date, 'now').mockImplementation(() => now);
    try {
      setup({ mods_collections: () => [collection({})] });
      expect(await screen.findByRole('region', { name: 'Collections' })).toBeVisible();
      cleanup();
      // Shown again right away: uses the fresh cache without asking again.
      const freshCalls = setup({ mods_collections: () => new Promise(() => undefined) });
      const freshStrip = await screen.findByRole('region', { name: 'Collections' });
      expect(within(freshStrip).getByRole('button', { name: 'Popular this week' })).toBeVisible();
      expect(named('mods_collections', freshCalls)).toHaveLength(0);
      cleanup();
      // Shown again once stale (> 5 min): shows the previous strip at once while asking again.
      now += 6 * 60_000;
      const staleCalls = setup({ mods_collections: () => new Promise(() => undefined) });
      const staleStrip = await screen.findByRole('region', { name: 'Collections' });
      expect(within(staleStrip).getByRole('button', { name: 'Popular this week' })).toBeVisible();
      expect(named('mods_collections', staleCalls)).toHaveLength(1);
    } finally {
      clock.mockRestore();
    }
  });

  it('asks for the collections again after the clock went back', async () => {
    let now = 1_000_000_000;
    const clock = vi.spyOn(Date, 'now').mockImplementation(() => now);
    try {
      const first = setup({ mods_collections: () => [] });
      await waitFor(() => {
        expect(named('mods_collections', first)).toHaveLength(1);
      });
      await screen.findByRole('article', { name: 'Sodium' });
      cleanup();
      now = 1_000_000;
      setup({ mods_collections: () => [collection({})] });
      expect(await screen.findByRole('region', { name: 'Collections' })).toBeVisible();
    } finally {
      clock.mockRestore();
    }
  });

  it('shows the catalog’s collections and lists one', async () => {
    const own = collection({
      id: 'fps',
      preset: false,
      titles: { en: 'x'.repeat(64), ru: 'Больше кадров' },
      notes: { en: 'Faster, same picture' },
      game: '1.21.1',
      loader: 'fabric',
      query: { sort: null, since: null, source: null, collection: 'fps' },
      count: 12,
    });
    const calls = setup({
      mods_collections: () => [
        collection({}),
        collection({
          id: 'new',
          query: { sort: 'new', since: 30, source: null, collection: null },
          count: 3,
        }),
        own,
        collection({ id: 'fourth', preset: false, titles: { ru: 'Четвёртая' }, count: 2 }),
      ],
    });
    const strip = await screen.findByRole('region', { name: 'Collections' });
    expect(named('mods_collections', calls)[0]?.args).toEqual({
      kind: 'mod',
      game: '1.21.1',
      loader: 'fabric',
    });
    // Three on a page.
    expect(within(strip).getAllByRole('listitem')).toHaveLength(3);
    const popular = within(strip).getByRole('button', { name: 'Popular this week' });
    expect(popular).toHaveAccessibleDescription(
      'Projects with the biggest jump in downloads this week',
    );
    // Three icons and the rest counted.
    expect(within(popular).getByText('+17')).toBeVisible();
    expect(
      within(strip).getByRole('button', { name: 'New in the catalog' }),
    ).toHaveAccessibleDescription('Added to the catalog in the last 30 days');
    // The owner's title, as text, in the source language when there is none in the language.
    const mine = within(strip).getByRole('button', { name: 'x'.repeat(64) });
    // Whether it fits is read out too.
    expect(mine).toHaveAccessibleDescription('Faster, same picture Works with your installation');
    expect(within(mine).getByText('Works with your installation')).toBeVisible();
    // The owner's words take their own direction; the launcher's take the interface's.
    expect(within(mine).getByText('Faster, same picture')).toHaveAttribute('dir', 'auto');
    expect(within(popular).getByText(/Projects with/)).not.toHaveAttribute('dir');

    const next = within(strip).getByRole('button', { name: 'Next collections' });
    next.focus();
    fireEvent.click(next);
    // A title in no language the launcher speaks still shows.
    expect(within(strip).getByRole('button', { name: 'Четвёртая' })).toHaveAccessibleDescription(
      'Alpha, Beta',
    );
    // Only project names: their own direction.
    expect(within(strip).getByText('Alpha, Beta')).toHaveAttribute('dir', 'auto');
    // At the end the arrow does nothing more, and keeps the focus.
    expect(next).toHaveAttribute('aria-disabled', 'true');
    expect(next).toHaveFocus();
    fireEvent.click(next);
    expect(within(strip).getByRole('button', { name: 'Четвёртая' })).toBeVisible();
    fireEvent.click(within(strip).getByRole('button', { name: 'All collections' }));
    expect(within(strip).getAllByRole('listitem')).toHaveLength(4);

    fireEvent.click(within(strip).getByRole('button', { name: 'Popular this week' }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({
      sort: 'trending',
      offset: 0,
    });
    const heading = screen.getByRole('heading', { name: 'Popular this week' });
    expect(heading).toHaveFocus();
    // Isolated, as an owner's title would need.
    expect(heading.querySelector('bdi')).not.toBeNull();
    // Chosen, the strip gives way to the list.
    expect(screen.queryByRole('region', { name: 'Collections' })).toBeNull();
    expect(screen.getByRole('group', { name: 'Active filters' })).toHaveTextContent(
      'Popular this week',
    );
    expect(screen.getByRole('combobox', { name: 'Sort by' })).toHaveDisplayValue(
      'Popular this week',
    );
  });

  it('lists an owner’s collection by its key, in the owner’s order', async () => {
    const calls = setup({
      mods_collections: () => [
        collection({
          id: 'fps',
          preset: false,
          titles: { en: 'More frames' },
          query: { sort: null, since: null, source: null, collection: 'fps' },
          // The strip's count is for its own filters only.
          count: 2,
        }),
      ],
      mods_search: (args) =>
        (args.query as { collection?: string }).collection === 'fps' ? hits(0, 3, 3) : page,
    });
    fireEvent.click(await screen.findByRole('button', { name: 'More frames' }));
    expect(await screen.findByText('Project 2')).toBeVisible();
    // No order of its own: relevance, which the catalog lists in the owner's order.
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({
      collection: 'fps',
      sort: null,
    });
    expect(screen.getByRole('combobox', { name: 'Sort by' })).toHaveDisplayValue('Relevance');
    expect(screen.getByText('3 projects for Minecraft 1.21.1 and Fabric')).toBeVisible();
  });

  it('stops the week’s popular at 20 under any filters, and drops it for another order', async () => {
    const calls = setup({
      mods_collections: () => [
        collection({ count: 5 }),
        collection({
          id: 'new',
          query: { sort: 'new', since: 30, source: null, collection: null },
          count: 3,
        }),
      ],
      mods_search: (args) => hits((args.query as { offset: number }).offset, 20, 300),
    });
    const strip = await screen.findByRole('region', { name: 'Collections' });
    fireEvent.click(within(strip).getByRole('button', { name: 'Popular this week' }));
    expect(await screen.findByText('20 projects for Minecraft 1.21.1 and Fabric')).toBeVisible();
    fireEvent.click(
      within(screen.getByRole('group', { name: 'Loader' })).getByRole('button', {
        name: 'Any',
      }),
    );
    // The strip's 5 was for Fabric; the week's list is 20 whatever the filters.
    expect(await screen.findByText('20 projects for Minecraft 1.21.1')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull();

    chooseOption(screen.getByRole('combobox', { name: 'Sort by' }), 'Name');
    expect(await screen.findByText('300 projects for Minecraft 1.21.1')).toBeVisible();
    expect(screen.getByRole('heading', { name: 'All mods' })).toBeVisible();
    expect(screen.queryByRole('group', { name: 'Active filters' })).toBeNull();
    expect(named('mods_search', calls).at(-1)?.args.query).toMatchObject({ sort: 'title' });

    // Other collections hold what the catalog finds, not the strip's count.
    const back = await screen.findByRole('region', { name: 'Collections' });
    fireEvent.click(within(back).getByRole('button', { name: 'New in the catalog' }));
    await waitFor(() => {
      expect(named('mods_search', calls).at(-1)?.args.query).toMatchObject({
        sort: 'new',
        since: 30,
      });
    });
    expect(await screen.findByText('300 projects for Minecraft 1.21.1')).toBeVisible();
    // Another order keeps it: its days still make it.
    chooseOption(screen.getByRole('combobox', { name: 'Sort by' }), 'Downloads');
    await waitFor(() => {
      expect(named('mods_search', calls).at(-1)?.args.query).toMatchObject({
        sort: 'downloads',
        since: 30,
      });
    });
    expect(screen.getByRole('heading', { name: 'New in the catalog' })).toBeVisible();
  });

  it('adds a project’s newest fitting version from its tile', async () => {
    const forge: ModsVersion = { ...version, id: 'v-forge', loaders: ['forge'] };
    const beta: ModsVersion = { ...version, id: 'v-beta', channel: 'beta' };
    const calls = setup({ mods_versions: () => [forge, beta, version] });
    await screen.findByText('Sodium');
    const add = screen.getByRole('button', { name: 'Add' });
    expect(add).toHaveAccessibleDescription('Sodium');
    fireEvent.click(add);
    expect(await screen.findByRole('dialog', { name: 'Add Sodium to Modded' })).toBeVisible();
    expect(named('mods_versions', calls)[0]?.args).toEqual({
      project: PROJECT,
      game: null,
      loader: null,
    });
    // A release before a beta, and only what the installation runs.
    await waitFor(() => {
      expect(named('mods_plan', calls)).toHaveLength(1);
    });
    expect(named('mods_plan', calls)[0]?.args.payload).toMatchObject({ version: VERSION });
  });

  it('opens the project from its tile when no version fits', async () => {
    setup({ mods_versions: () => [{ ...version, loaders: ['forge'] }] });
    await screen.findByText('Sodium');
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    // The tile is an article of the same name: the page's way back says it opened.
    expect(await screen.findByRole('button', { name: 'Back to results' })).toBeVisible();
    const article = await screen.findByRole('article', { name: 'Sodium' });
    expect(
      await within(article).findByRole('button', { name: 'Add to installation' }),
    ).toBeDisabled();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('offers no Add without an installation or on modpacks', async () => {
    setup({}, 'mod', null);
    expect(await screen.findByText('Sodium')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Add' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Open' })).toBeVisible();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('loads the next page as the list end nears, with the search as sent', async () => {
    const watched = new Set<IntersectionObserverCallback>();
    class Watcher {
      callback: IntersectionObserverCallback;
      constructor(callback: IntersectionObserverCallback) {
        this.callback = callback;
        watched.add(callback);
      }
      observe() {
        // Nothing: the test calls back.
      }
      disconnect() {
        watched.delete(this.callback);
      }
    }
    const near = () => {
      const entries = [{ isIntersecting: true }] as IntersectionObserverEntry[];
      for (const callback of watched) callback(entries, {} as IntersectionObserver);
    };
    vi.stubGlobal('IntersectionObserver', Watcher);
    const calls = setup({
      mods_search: (args) => {
        const { offset } = args.query as { offset: number };
        return hits(offset, offset === 0 ? 20 : 5, 25);
      },
    });
    expect(await screen.findByText('Project 0')).toBeVisible();
    // Typed but not sent (a word still being composed is never sent, however slow the
    // machine): the next page keeps the search the list shows.
    const box = screen.getByLabelText('Search');
    fireEvent.compositionStart(box);
    fireEvent.change(box, { target: { value: 'typed' } });
    near();
    expect(await screen.findByText('Project 24')).toBeVisible();
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({ text: '', offset: 20 });
    // All 25 are there: nothing more is watched for.
    await waitFor(() => {
      expect(watched.size).toBe(0);
    });
    near();
    expect(named('mods_search', calls)).toHaveLength(2);
  });

  it('offers to try again when a later page does not come', async () => {
    let fail = true;
    const calls = setup({
      mods_search: (args) => {
        const { offset } = args.query as { offset: number };
        if (offset > 0 && fail) throw new Error('offline');
        return hits(offset, offset === 0 ? 20 : 5, 25);
      },
    });
    // Found by their words: over twenty tiles one role query takes a quarter of a second
    // in jsdom, so roles are asked for only inside the row that offers the retry.
    // Without IntersectionObserver (jsdom), the list ends with a button.
    fireEvent.click(await screen.findByText('Show more', { selector: 'button' }));
    const row = await screen.findByText('Couldn’t load more projects.');
    expect(row).toBeVisible();
    expect(screen.getByText('Project 19')).toBeVisible();
    fail = false;
    fireEvent.click(within(row).getByRole('button', { name: 'Try again' }));
    // The button goes while the page comes: the focus waits on the list's last project.
    expect(screen.getByText('Project 19', { selector: 'button' })).toHaveFocus();
    expect(await screen.findByText('Project 24')).toBeVisible();
    expect(named('mods_search', calls)).toHaveLength(3);
  });

  it('ends the list when a later page brings nothing new', async () => {
    // An observer that answers as soon as it watches, as browsers do.
    class Watcher {
      callback: IntersectionObserverCallback;
      constructor(callback: IntersectionObserverCallback) {
        this.callback = callback;
      }
      observe() {
        queueMicrotask(() => {
          this.callback(
            [{ isIntersecting: true }] as IntersectionObserverEntry[],
            this as unknown as IntersectionObserver,
          );
        });
      }
      disconnect() {
        // Nothing to let go.
      }
    }
    vi.stubGlobal('IntersectionObserver', Watcher);
    // The catalog's order moved: the next page holds projects already listed.
    const calls = setup({
      mods_search: (args) => {
        const { offset } = args.query as { offset: number };
        return offset === 0 ? hits(0, 20, 25) : hits(15, 5, 25);
      },
    });
    expect(await screen.findByText('Project 19')).toBeVisible();
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(named('mods_search', calls)).toHaveLength(2);
  });

  it('notes how far down the list got while it grows', async () => {
    setup({
      mods_search: (args) => {
        const { offset } = args.query as { offset: number };
        return hits(offset, offset === 0 ? 20 : 5, 25);
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Show more' }));
    expect(await screen.findByText('Project 24')).toBeVisible();
    // Written now: a run can end with the catalog on screen. The effect that writes it can
    // run a task after the list shows.
    await waitFor(() => {
      expect(
        JSON.parse(window.localStorage.getItem('launcher.mods.place') ?? 'null'),
      ).toMatchObject({
        search: JSON.stringify(['mod', '', '1.21.1', 'fabric', 'downloads', [], null]),
        count: 25,
      });
    });
  });

  it('keeps its place when a project opens and the player comes back', async () => {
    const to = vi.fn((options: ScrollToOptions) => {
      Object.defineProperty(window, 'scrollY', { value: options.top, configurable: true });
    });
    vi.stubGlobal('scrollTo', to);
    const calls = setup(fresh);
    expect(await screen.findByText('Sodium')).toBeVisible();
    Object.defineProperty(window, 'scrollY', { value: 1500, configurable: true });
    fireEvent.click(screen.getByRole('button', { name: /^Sodium/ }));
    expect(await screen.findByText(/Not in the catalog yet/)).toBeVisible();
    // Only the page's own way back; the catalog's head and tabs are gone.
    expect(screen.queryByRole('tablist')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Back to results' }));
    expect(await screen.findByRole('tabpanel', { name: 'Mods' })).toBeVisible();
    expect(screen.getByText('Sodium')).toBeVisible();
    expect(named('mods_search', calls)).toHaveLength(1);
    // The page opened at the top, and the list came back where it was.
    expect(to.mock.calls).toEqual([
      [{ top: 0, behavior: 'auto' }],
      [{ top: 1500, behavior: 'auto' }],
    ]);
    Object.defineProperty(window, 'scrollY', { value: 0, configurable: true });
  });

  it('asks again on return when the new search had not answered', async () => {
    let hold = false;
    const calls = setup({
      ...fresh,
      mods_search: () => (hold ? new Promise(() => undefined) : page),
    });
    expect(await screen.findByText('Sodium')).toBeVisible();
    hold = true;
    fireEvent.click(
      within(screen.getByRole('group', { name: 'Loader' })).getByRole('button', {
        name: 'Any',
      }),
    );
    // The old list waits, and the status does not give its count for the new filters.
    const status = within(screen.getByRole('region', { name: 'All mods' })).getByRole('status');
    expect(status).toHaveTextContent('Loading…');
    expect(screen.getByRole('button', { name: /^Sodium/ }).closest('ul')).toHaveAttribute(
      'aria-busy',
      'true',
    );
    fireEvent.click(screen.getByRole('button', { name: /^Sodium/ }));
    expect(await screen.findByText(/Not in the catalog yet/)).toBeVisible();
    hold = false;
    fireEvent.click(screen.getByRole('button', { name: 'Back to results' }));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(3);
    });
    expect(named('mods_search', calls)[2]?.args.query).toMatchObject({ loader: null });
    expect(await screen.findByText('1 project for Minecraft 1.21.1')).toBeVisible();
  });

  it('opens the add dialog only for the last tile pressed', async () => {
    const answers: ((list: ModsVersion[]) => void)[] = [];
    const first = page.hits[0];
    if (first === undefined) throw new Error('the fixture changed');
    const beta: ModsHit = { ...first, id: 'p-beta', slug: 'beta', title: 'Beta' };
    const calls = setup({
      mods_search: () => ({ total: 2, hits: [first, beta] }),
      mods_versions: () =>
        new Promise<ModsVersion[]>((resolve) => {
          answers.push(resolve);
        }),
    });
    expect(await screen.findByText('Beta')).toBeVisible();
    const [sodium, other] = screen.getAllByRole('button', { name: 'Add' });
    if (sodium === undefined || other === undefined) throw new Error('two tiles');
    fireEvent.click(sodium);
    fireEvent.click(other);
    await waitFor(() => {
      expect(answers).toHaveLength(2);
    });
    // Sodium's answer comes late: it opens nothing.
    answers[0]?.([version]);
    answers[1]?.([{ ...version, id: 'v-beta', projectId: 'p-beta' }]);
    expect(await screen.findByRole('dialog', { name: 'Add Beta to Modded' })).toBeVisible();
    await waitFor(() => {
      expect(named('mods_plan', calls)).toHaveLength(1);
    });
    expect(named('mods_plan', calls)[0]?.args.payload).toMatchObject({ version: 'v-beta' });
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
  });

  it('drops a quick add when “Add to the catalog” opens meanwhile', async () => {
    const answers: ((list: ModsVersion[]) => void)[] = [];
    setup({
      mods_versions: () =>
        new Promise<ModsVersion[]>((resolve) => {
          answers.push(resolve);
        }),
    });
    expect(await screen.findByText('Sodium')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(answers).toHaveLength(1);
    });
    await fromCatalogMenu('Add to the catalog');
    const dialog = await screen.findByRole('dialog', { name: 'Add to the catalog' });
    fireEvent.change(within(dialog).getByRole('textbox'), { target: { value: 'my words' } });
    // Nothing fits: without the drop, the project page would open and close the dialog.
    answers[0]?.([]);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(within(dialog).getByRole('textbox')).toHaveValue('my words');
    expect(screen.queryByText(/Not in the catalog yet/)).toBeNull();
  });

  it('adds the version made for the installation’s game from any kind’s tile', async () => {
    const first = page.hits[0];
    if (first === undefined) throw new Error('the fixture changed');
    const newer: ModsVersion = { ...version, id: 'v-1214', games: ['1.21.4'], loaders: [] };
    const fitting: ModsVersion = { ...version, id: 'v-1211', games: ['1.21.1'], loaders: [] };
    const calls = setup(
      {
        mods_search: () => ({ total: 1, hits: [{ ...first, kind: 'resourcepack', loaders: [] }] }),
        mods_versions: () => [newer, fitting],
      },
      'resourcepack',
    );
    expect(await screen.findByText('Sodium')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(named('mods_plan', calls)).toHaveLength(1);
    });
    expect(named('mods_plan', calls)[0]?.args.payload).toMatchObject({ version: 'v-1211' });
  });

  it('starts “Add to the catalog” from the open tab’s words only', async () => {
    setup();
    expect(await screen.findByText('Sodium')).toBeVisible();
    fireEvent.change(screen.getByLabelText('Search'), { target: { value: 'sodium' } });
    await fromCatalogMenu('Add to the catalog');
    const dialog = await screen.findByRole('dialog', { name: 'Add to the catalog' });
    expect(within(dialog).getByRole('textbox')).toHaveValue('sodium');
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    for (const tab of ['Installed', 'Shaders']) {
      fireEvent.click(screen.getByRole('tab', { name: tab }));
      await fromCatalogMenu('Add to the catalog');
      const again = await screen.findByRole('dialog', { name: 'Add to the catalog' });
      expect(within(again).getByRole('textbox')).toHaveValue('');
      fireEvent.keyDown(window, { key: 'Escape' });
      await waitFor(() => {
        expect(screen.queryByRole('dialog')).toBeNull();
      });
    }
  });

  it('marks where an earlier run stopped on the same search', async () => {
    // A mark from an earlier run: before this one started.
    window.localStorage.setItem(
      'launcher.mods.place',
      JSON.stringify({
        search: JSON.stringify(['mod', '', '1.21.1', 'fabric', 'downloads', [], null]),
        count: 2,
        at: yesterdayNoon(),
      }),
    );
    setup({ mods_search: () => hits(0, 4, 4) });
    expect(await screen.findByText('Project 3')).toBeVisible();
    const items = screen.getAllByRole('listitem').map((item) => item.textContent);
    const at = items.findIndex((text) => text.startsWith('You left off here'));
    expect(items[at]).toBe('You left off here yesterday');
    expect(items[at + 1]).toMatch(/^Project 2/);
  });

  it('keeps the mark when the player comes back before the first search answered', async () => {
    window.localStorage.setItem(
      'launcher.mods.place',
      JSON.stringify({
        search: JSON.stringify(['mod', '', '1.21.1', 'fabric', 'downloads', [], null]),
        count: 2,
        at: yesterdayNoon(),
      }),
    );
    let hold = true;
    setup({
      mods_search: (args) =>
        hold && (args.query as { kind: string }).kind === 'mod'
          ? new Promise(() => undefined)
          : hits(0, 4, 4),
    });
    await screen.findByRole('tabpanel', { name: 'Mods' });
    fireEvent.click(screen.getByRole('tab', { name: 'Shaders' }));
    hold = false;
    fireEvent.click(screen.getByRole('tab', { name: 'Mods' }));
    expect(await screen.findByText('Project 3')).toBeVisible();
    expect(screen.getByText('You left off here yesterday')).toBeVisible();
  });

  it('forgets a mark that is unsound', async () => {
    window.localStorage.setItem('launcher.mods.place', '{"search":1,"count":"2"}');
    setup({ mods_search: () => hits(0, 4, 4) });
    expect(await screen.findByText('Project 3')).toBeVisible();
    expect(screen.queryByText(/You left off here/)).toBeNull();
  });

  it('turns off what fits the installation in one search', async () => {
    const calls = setup();
    const fits = await screen.findByRole('switch', { name: 'Only compatible ones' });
    expect(fits).toBeChecked();
    fireEvent.click(fits);
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({ game: null, loader: null });
    expect(screen.getByRole('switch')).not.toBeChecked();
    fireEvent.click(screen.getByRole('switch'));
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(3);
    });
    expect(named('mods_search', calls)[2]?.args.query).toMatchObject({
      game: '1.21.1',
      loader: 'fabric',
    });
  });

  it('shows phone warnings on a phone, and no mark for the versions the phones checked', async () => {
    const agent = vi.spyOn(window.navigator, 'userAgent', 'get');
    agent.mockReturnValue('Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36');
    try {
      const v = (n: number, extra: Partial<ModsVersion>) => ({
        ...version,
        id: `00000000-0000-4000-8000-0000000000${String(20 + n)}`,
        number: `0.${String(n)}`,
        name: `Sodium 0.${String(n)}`,
        published: 1_760_000_000 - n,
        games: ['1.21.1'],
        loaders: ['fabric'],
        ...extra,
      });
      setup({
        ...fresh,
        mods_versions: () => [
          v(1, {
            phone: [
              {
                game: '1.21.1',
                loader: 'fabric',
                loaderVersion: '0.20.1',
                phones: 3,
                passed: 3,
                at: 1_762_740_000,
              },
            ],
          }),
          v(2, { pcOnly: ['windows', 'macos', 'linux'] }),
        ],
      });
      // The catalog has no filter for the phones' check.
      const filters = await screen.findByRole('button', { name: 'Filters' });
      fireEvent.click(filters);
      expect(screen.queryByRole('switch', { name: 'Tested on phones' })).toBeNull();
      fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
      const article = await screen.findByRole('article', { name: 'Sodium' });
      // The panel takes the place of its placeholder once the versions are counted.
      const panel = () => within(article).getByRole('region', { name: 'Versions' });
      await waitFor(() => {
        expect(within(panel()).queryAllByRole('rowheader')).toHaveLength(2);
      });
      const versions = panel();
      // A version whose libraries are only for computers says so, and why.
      const pcOnly = within(versions).getAllByText('Computers only');
      expect(pcOnly).toHaveLength(1);
      expect(pcOnly[0]?.closest('span')?.title).toBe(
        'Won’t start: it only has libraries for Windows, macOS, and Linux on a computer, none for phones.',
      );
      expect(within(versions).queryByText('Checked on a phone')).toBeNull();
    } finally {
      agent.mockRestore();
    }
  });

  it('says where each version starts, on a phone and on a computer', async () => {
    const t = strings.mods.project;
    const v = (n: number, extra: Partial<ModsVersion>) => ({
      ...version,
      id: `00000000-0000-4000-8000-0000000000${String(20 + n)}`,
      number: `0.${String(n)}`,
      name: `Sodium 0.${String(n)}`,
      published: 1_760_000_000 - n,
      games: ['1.21.1'],
      loaders: ['fabric'],
      ...extra,
    });
    const platforms = Object.keys(t.pcOnlyPlatforms);
    const reasons = Object.keys(t.phoneFailReasons) as ModsPhoneFailCheck['reason'][];
    const list = [
      v(1, { nativeCompat: 'os_incompatible' }),
      v(2, { nativeCompat: 'likely_incompatible', nativePlatforms: platforms }),
      v(3, { pcOnly: ['windows', 'macos'] }),
      v(4, {
        phoneFail: reasons.map((reason, i) => ({
          game: `1.21.${String(i)}`,
          loader: 'fabric',
          loaderVersion: '0.20.1',
          phones: 3,
          passed: i % 2,
          failed: 3 - (i % 2),
          failedSlots: [],
          at: 1_762_740_000,
          reason,
        })),
      }),
      v(5, { phoneRisks: ['vulkan_only', 'desktop_gui'] }),
      v(6, { goneAt: 1_762_740_000 }),
      v(7, {
        phone: [
          {
            game: '1.21.1',
            loader: 'fabric',
            loaderVersion: '0.20.1',
            phones: 3,
            passed: 2,
            at: 1_762_740_000,
          },
        ],
      }),
    ];
    const agent = vi.spyOn(window.navigator, 'userAgent', 'get');
    try {
      for (const device of ['Mozilla/5.0 (Linux; Android 16)', 'Mozilla/5.0 (X11; Linux)']) {
        agent.mockReturnValue(device);
        setup({
          ...fresh,
          mods_versions: () => list,
          mods_version: (args) =>
            list.find((one) => one.id === (args as { version: string }).version) ?? version,
        });
        fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
        const article = await screen.findByRole('article', { name: 'Sodium' });
        for (const one of list) {
          fireEvent.click(
            await within(article).findByRole('button', {
              name: `What’s new in \u2068${one.number}\u2069`,
            }),
          );
          const dialog = await screen.findByRole('dialog', { name: /^What’s new in/ });
          await waitFor(() => {
            expect(within(dialog).getByText(t.noChanges)).toBeInTheDocument();
          });
          fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
          await waitFor(() => {
            expect(screen.queryByRole('dialog')).toBeNull();
          });
        }
        cleanup();
      }
    } finally {
      agent.mockRestore();
    }
  }, 20_000);

  it('says why each request to add failed', async () => {
    const failures = Object.keys(strings.mods.requests.failures);
    const request = (error: string | null, i: number): ModsImportRequest => ({
      id: String(i),
      input: `modrinth.com/mod/${String(i)}`,
      state: error === null ? 'ready' : 'failed',
      error,
      projectId: error === null ? PROJECT : null,
      candidates: [],
      created: 0,
      finished: 1,
    });
    setup(
      { ...fresh, mods_imports: () => [...failures, null].map(request) },
      'mod',
      fabric.id,
      [fabric],
      true,
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Mine/ }));
    for (const text of Object.values(strings.mods.requests.failures))
      expect((await screen.findAllByText(text))[0]).toBeInTheDocument();
  });

  it('says what to do when nothing is found', async () => {
    const calls = setup({ mods_search: () => ({ total: 0, hits: [] }) });
    expect(await screen.findByText('Nothing found.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Show incompatible ones too' }));
    expect(screen.getByRole('heading', { name: 'All mods' })).toHaveFocus();
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Suggest it for the catalog' }));
    expect(await screen.findByRole('dialog', { name: 'Add to the catalog' })).toBeVisible();
  });

  it('says when the catalog does not answer and tries again', async () => {
    let fail = true;
    const calls = setup({
      mods_search: () => {
        if (fail) throw new Error('offline');
        return page;
      },
    });
    const retry = await screen.findByRole('button', { name: 'Try again' });
    fail = false;
    fireEvent.click(retry);
    // The notice goes while the search runs: the focus waits on the list's heading.
    expect(screen.getByRole('heading', { name: 'All mods' })).toHaveFocus();
    expect(await screen.findByText('Sodium')).toBeVisible();
    expect(named('mods_search', calls)).toHaveLength(2);
  });

  it('asks again by itself, once, when the internet returns', async () => {
    let fail = true;
    const calls = setup({
      mods_search: () => {
        if (fail) throw new Error('offline');
        return page;
      },
    });
    cleanup();
    calls.length = 0;
    const at = (network: 'offline' | 'online') => (
      <ModsView
        snapshot={snapshotFixture({ instances: [fabric], network })}
        instanceId={fabric.id}
        section="mod"
        onSection={vi.fn()}
        onInstance={vi.fn()}
      />
    );
    const { rerender } = render(at('offline'));
    expect(await screen.findByText('No internet')).toBeVisible();
    fail = false;
    rerender(at('online'));
    expect(await screen.findByText('Sodium')).toBeVisible();
    expect(named('mods_search', calls)).toHaveLength(2);
  });

  it('drops the old list when a new search fails', async () => {
    let fail = false;
    setup({
      mods_search: () => {
        if (fail) throw new Error('offline');
        return page;
      },
    });
    expect(await screen.findByText('Sodium')).toBeVisible();
    fail = true;
    fireEvent.click(
      within(screen.getByRole('group', { name: 'Loader' })).getByRole('button', {
        name: 'Any',
      }),
    );
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeVisible();
    // Its projects answered other filters: they do not stay under the new ones.
    expect(screen.queryByText('Sodium')).toBeNull();
  });

  it('offers the game versions in a list on a press, narrowed by typing', async () => {
    const release = (id: string, more: Record<string, unknown> = {}) => ({
      id,
      versionType: 'release',
      releaseTime: null,
      availability: 'available',
      ...more,
    });
    const calls = setup({
      list_supported_versions: () => ({
        versions: [
          release('1.21.4'),
          release('24w14a', { versionType: 'snapshot' }),
          release('1.21.1'),
          release('2.0', { special: 'april_fools' }),
          release('1.20.1'),
        ],
        fetchedAt: null,
        stale: false,
      }),
    });
    await screen.findByText('Sodium');
    const field = screen.getByRole('combobox', { name: 'Game version' });
    expect(field).toHaveAttribute('aria-expanded', 'false');
    const words = (list: HTMLElement) =>
      within(list)
        .getAllByRole('option')
        .map((option) => option.textContent);

    // A press opens the whole list on the installation's version.
    fireEvent.click(field);
    const list = await screen.findByRole('listbox', { name: 'Game versions' });
    await waitFor(() => {
      expect(words(list)).toEqual(['Any', '1.21.4', '1.21.1this installation', '1.20.1']);
    });
    expect(field).toHaveAttribute('aria-expanded', 'true');
    const own = within(list).getByRole('option', { name: /1\.21\.1/ });
    expect(own).toHaveAttribute('aria-selected', 'true');
    expect(field).toHaveAttribute('aria-activedescendant', own.id);

    // Typing narrows it, and searches nothing yet.
    fireEvent.change(field, { target: { value: '1.20' } });
    expect(words(list)).toEqual(['1.20.1']);
    expect(named('mods_search', calls)).toHaveLength(1);
    fireEvent.click(within(list).getByRole('option', { name: '1.20.1' }));
    expect(list).not.toBeVisible();
    expect(field).toHaveValue('1.20.1');
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(2);
    });
    expect(named('mods_search', calls)[1]?.args.query).toMatchObject({ game: '1.20.1' });

    // The keys: the arrows open and move, Escape closes, Enter chooses.
    fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(words(list)).toHaveLength(4);
    expect(field).toHaveAttribute(
      'aria-activedescendant',
      within(list).getByRole('option', { name: '1.20.1' }).id,
    );
    fireEvent.keyDown(field, { key: 'Escape' });
    expect(field).toHaveAttribute('aria-expanded', 'false');
    fireEvent.keyDown(field, { key: 'ArrowDown' });
    fireEvent.keyDown(field, { key: 'ArrowDown' });
    expect(field).toHaveAttribute(
      'aria-activedescendant',
      within(list).getByRole('option', { name: 'Any' }).id,
    );
    fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => {
      expect(named('mods_search', calls)).toHaveLength(3);
    });
    expect(named('mods_search', calls)[2]?.args.query).toMatchObject({ game: null });
    expect(field).toHaveValue('');
    expect(field).toHaveAttribute('aria-expanded', 'false');
  });

  it('refuses a game version the catalog would not take', async () => {
    const calls = setup();
    await screen.findByText('Sodium');
    fireEvent.change(screen.getByLabelText('Game version'), {
      target: { value: '1.21<script>' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Find' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/letters, numbers and dots/);
    expect(screen.getByLabelText('Game version')).toHaveAttribute('aria-invalid', 'true');
    expect(named('mods_search', calls)).toHaveLength(1);
  });

  it('offers the installations to choose from on Installed with none chosen', async () => {
    const older = instanceFixture({
      id: '11111111-2222-4333-8444-555555555555',
      displayName: 'Older',
      lastPlayedAt: '2026-10-01T10:00:00Z',
    });
    const newer = instanceFixture({
      id: '66666666-7777-4888-9999-aaaaaaaaaaaa',
      displayName: 'Newer',
      lastPlayedAt: '2026-10-20T10:00:00Z',
    });
    const calls = setup({}, 'installed', null, [fabric, older, newer]);
    const choose = await screen.findByRole('region', { name: 'Choose an installation' });
    expect(
      within(choose).getByText(/Its mods, resource packs and shaders will show up/),
    ).toBeVisible();
    // The last played first.
    expect(
      within(choose)
        .getAllByRole('button')
        .map((button) => button.querySelector('bdi')?.textContent),
    ).toEqual(['Newer', 'Older', 'Modded']);
    fireEvent.click(within(choose).getByRole('button', { name: /Older/ }));
    await waitFor(() => {
      expect(named('mods_content', calls).at(-1)?.args).toMatchObject({ instanceId: older.id });
    });
    expect(screen.queryByRole('region', { name: 'Choose an installation' })).toBeNull();
  });

  it('says how to make an installation when there is none to choose', async () => {
    setup({}, 'installed', null, []);
    const choose = await screen.findByRole('region', { name: 'Choose an installation' });
    expect(choose).toHaveTextContent(/any installations yet/);
    expect(within(choose).queryByRole('button')).toBeNull();
  });

  it('moves between the tabs with the arrow keys', async () => {
    setup();
    const tabs = await screen.findByRole('tablist', { name: 'Sections' });
    const mods = within(tabs).getByRole('tab', { name: 'Mods' });
    expect(mods).toHaveAttribute('aria-selected', 'true');
    expect(
      within(tabs)
        .getAllByRole('tab')
        .map((tab) => tab.tabIndex),
    ).toEqual([0, -1, -1, -1, -1, -1, -1]);
    mods.focus();
    fireEvent.keyDown(mods, { key: 'ArrowRight' });
    const packs = within(tabs).getByRole('tab', { name: 'Resource packs' });
    expect(packs).toHaveFocus();
    expect(packs).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(packs, { key: 'End' });
    expect(within(tabs).getByRole('tab', { name: 'Installed' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement ?? tabs, { key: 'ArrowRight' });
    expect(mods).toHaveFocus();
    fireEvent.keyDown(mods, { key: 'ArrowLeft' });
    expect(within(tabs).getByRole('tab', { name: 'Installed' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement ?? tabs, { key: 'Home' });
    expect(mods).toHaveFocus();
    expect(screen.getByRole('tabpanel', { name: 'Mods' })).toBeVisible();
  });
});

describe('Project page', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  /** Opens Sodium's page from its tile. */
  // The panel of the loaded page: a stand-in with the same name, which another element
  // replaces, shows while the project's facts load.
  function versionsPanel(article: HTMLElement) {
    return waitFor(() => {
      const panel = within(article).getByRole('region', { name: 'Versions' });
      expect(panel).not.toHaveAttribute('aria-busy', 'true');
      return panel;
    });
  }

  async function openSodium() {
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    expect(await screen.findByRole('button', { name: 'Back to results' })).toBeVisible();
    const article = await screen.findByRole('article', { name: 'Sodium' });
    // The focus starts on the project's name.
    await waitFor(() => {
      expect(within(article).getByRole('heading', { level: 2 })).toHaveFocus();
    });
    return article;
  }

  const file = (
    projectId: string,
    versionId: string,
    path: string,
  ): ContentView['items'][number] => ({
    path,
    folder: 'mods',
    name: path.slice('mods/'.length),
    world: null,
    enabled: true,
    size: 1024,
    directory: false,
    projectId,
    versionId,
    title: null,
    versionNumber: null,
    icon: null,
    dependency: false,
    source: null,
    fromPack: false,
    pinned: false,
  });

  it('plays the long video review over the written one, with the trailer beside it', async () => {
    const poster = 'https://files-mods.lapi.sh/i/' + 'a'.repeat(64) + '.jpg';
    const short = {
      lang: 'en',
      youtube: 'b25gytL76C4',
      file: null,
      poster,
      seconds: 40,
      title: null,
    };
    const long = {
      ...short,
      youtube: 'aaaaaaaaaaa',
      poster: poster.replace('aaa', 'bbb'),
      seconds: 304,
      title: 'Minecraft without an Elytra: a hook, a paraglider and a lava escape',
    };
    const played = vi.fn(() => null);
    setup({
      ...fresh,
      mods_project: () => ({ ...project, trailers: [short], videos: [long] }),
      feed_play: played,
      mods_review: () => ({
        at: 1_800_000_000,
        lang: 'en',
        summary: 'A hook.',
        sections: [
          {
            heading: 'What it adds',
            list: false,
            claims: [{ text: 'The hook flies out on a rope and pulls you up.', lead: true }],
            pictures: [],
            tables: [],
          },
        ],
        table: [],
        tableAt: 0,
      }),
    });
    const article = await openSodium();
    const buttons = within(article).getAllByRole('button', { name: /^Video review.*5 minutes$/ });
    // Over the review on a computer, under the card on a phone.
    expect(buttons).toHaveLength(2);
    for (const button of buttons) fireEvent.click(button);
    await waitFor(() => {
      expect(played).toHaveBeenCalledTimes(2);
    });
    expect(played).toHaveBeenCalledWith(expect.objectContaining({ kind: 'yt', id: 'aaaaaaaaaaa' }));
    // The trailer stands once on a computer: beside the long review, not in the strip too.
    expect(within(article).queryByRole('button', { name: 'Watch the trailer' })).toBeNull();
    expect(within(article).getAllByRole('button', { name: 'Trailer' })).toHaveLength(2);
  });

  it('shows the kind, categories, authors, facts and the project’s sites', async () => {
    setup({
      ...fresh,
      mods_project: () => ({
        ...project,
        authors: ['jellysquid', 'IMS', 'Kroppeb', 'Rob'].map((name) => ({ name, role: '' })),
        sources: [
          { source: 'modrinth', url: 'https://modrinth.com/mod/sodium' },
          { source: 'external', url: 'https://example.com/sodium' },
        ],
      }),
    });
    const article = await openSodium();
    const card = within(article).getByRole('region', { name: 'Sodium' });
    expect(within(card).getByText('Mod')).toBeVisible();
    expect(within(card).getByText('Performance')).toBeVisible();
    expect(within(card).getByText('⁨jellysquid, IMS, Kroppeb⁩ and 1 more')).toBeVisible();
    const fact = (name: string) => within(card).getByText(name).nextElementSibling;
    expect(fact('Downloads')).toHaveTextContent('1.5K');
    expect(fact('License')).toHaveTextContent('LGPL-3.0');
    expect(fact('Source')).toHaveTextContent(/^Modrinth$/);
    await waitFor(() => {
      expect(fact('Versions')).toHaveTextContent('1, for ⁨1.21.1⁩');
    });
    expect(within(card).getByRole('button', { name: 'Open author’s site' })).toHaveTextContent(
      'Author’s site',
    );
    fireEvent.click(within(card).getByRole('button', { name: 'Open on Modrinth' }));
    const dialog = screen.getByRole('dialog', { name: 'Open this link?' });
    expect(within(dialog).getByText('https://modrinth.com/mod/sodium')).toBeVisible();
  });

  it('shows Fenek Studio as sole source and hides Modrinth/CurseForge mirrors on studio projects', async () => {
    const baseHit = page.hits[0];
    if (baseHit === undefined) throw new Error('missing base hit');
    setup({
      ...fresh,
      mods_search: () => ({
        total: 1,
        hits: [
          {
            ...baseHit,
            kind: 'resourcepack',
            slug: 'fenek-crisp-32x',
            title: 'Fenek Crisp 32x',
            author: 'Fenek Studio',
            sources: ['studio', 'modrinth', 'curseforge'],
            loaders: [],
          },
        ],
      }),
      mods_project: () => ({
        ...project,
        kind: 'resourcepack',
        slug: 'fenek-crisp-32x',
        title: 'Fenek Crisp 32x',
        authors: [{ name: 'Fenek Studio', role: 'owner' }],
        sources: [
          { source: 'studio', url: null },
          { source: 'modrinth', url: 'https://modrinth.com/resourcepack/fenek-crisp-32x' },
          {
            source: 'curseforge',
            url: 'https://www.curseforge.com/minecraft/texture-packs/fenek-crisp-32x',
          },
        ],
      }),
    });
    const tile = await screen.findByRole('article', { name: 'Fenek Crisp 32x' });
    expect(within(tile).getByText('Fenek Studio')).toBeVisible();

    fireEvent.click(within(tile).getByRole('button', { name: 'Fenek Crisp 32x' }));
    const article = await screen.findByRole('article', { name: 'Fenek Crisp 32x' });
    const card = within(article).getByRole('region', { name: 'Fenek Crisp 32x' });
    const fact = (name: string) => within(card).getByText(name).nextElementSibling;
    expect(fact('Source')).toHaveTextContent(/^Fenek Studio$/);
    expect(within(card).queryByRole('button', { name: 'Open on Modrinth' })).toBeNull();
    expect(within(card).queryByRole('button', { name: 'Open on CurseForge' })).toBeNull();
    expect(within(card).getByRole('button', { name: 'Share' })).toBeVisible();
  });

  it('says the catalog checked the file Add takes', async () => {
    setup({
      ...fresh,
      mods_versions: () => [
        { ...version, saved: 'all', files: version.files.map((f) => ({ ...f, checked: true })) },
      ],
    });
    const article = await openSodium();
    await waitFor(() => {
      const source = within(article).getByText('Source').nextElementSibling as HTMLElement;
      expect(source).toHaveTextContent('Modrinth');
      expect(within(source).getByRole('button', { name: 'Checked by the catalog' })).toBeVisible();
    });
    const badge = within(article).getByRole('button', { name: 'Checked by the catalog' });
    fireEvent.click(badge);
    expect(
      await screen.findByRole('tooltip', {
        name: 'Checked by the catalog: the file is stored on our servers and passed a safety check.',
      }),
    ).toBeVisible();
    // Kept: nothing to save.
    expect(within(article).queryByText(/Not in the catalog yet/)).toBeNull();
  });

  it('says when the installation has the version Add would take', async () => {
    const older: ModsVersion = {
      ...version,
      id: 'v-old',
      number: '0.5.0',
      published: 1_750_000_000,
    };
    setup({ mods_versions: () => [version, older] });
    const article = await openSodium();
    expect(
      await within(article).findByText(
        'Already in “\u2068Modded\u2069”: version \u20680.6.0\u2069.',
      ),
    ).toBeVisible();
    expect(within(article).queryByRole('button', { name: /to installation$/ })).toBeNull();
    const row = (await within(article).findByRole('rowheader', { name: /0\.6\.0/ })).closest('tr');
    expect(within(row as HTMLElement).getByText('Installed')).toBeVisible();
  });

  it('updates an older version in place, from the card or a row', async () => {
    const older: ModsVersion = {
      ...version,
      id: 'v-old',
      number: '0.5.0',
      published: 1_750_000_000,
    };
    const calls = setup({
      mods_versions: () => [version, older],
      mods_content: () => ({ ...NOTHING, items: [file(PROJECT, 'v-old', 'mods/sodium-0.5.jar')] }),
    });
    const article = await openSodium();
    fireEvent.click(
      await within(article).findByRole('button', { name: 'Update to \u20680.6.0\u2069' }),
    );
    expect(await screen.findByRole('dialog', { name: 'Add Sodium to Modded' })).toBeVisible();
    await waitFor(() => {
      expect(named('mods_plan', calls)).toHaveLength(1);
    });
    expect(named('mods_plan', calls)[0]?.args.payload).toEqual({
      instanceId: fabric.id,
      version: VERSION,
      world: null,
      replaces: 'mods/sodium-0.5.jar',
    });
    const row = within(article)
      .getByRole('rowheader', { name: /0\.5\.0/ })
      .closest('tr');
    expect(within(row as HTMLElement).getByText('Installed')).toBeVisible();
  });

  it('asks for an installation first, then shows what fits the one chosen', async () => {
    setup(fresh, 'mod', null);
    const article = await openSodium();
    const choose = await within(article).findByRole('button', { name: 'Choose an installation' });
    expect(
      within(article).getByText('Choose an installation at the top to add a version to it.'),
    ).toBeVisible();
    fireEvent.click(choose);
    const select = screen.getByLabelText('Installation');
    expect(select).toHaveFocus();
    // Nothing is "for the installation" yet: no switch, and no row is a misfit.
    expect(within(article).queryByRole('switch')).toBeNull();
    const row = (await within(article).findByRole('rowheader', { name: /0\.6\.0/ })).closest('tr');
    expect(row).toHaveTextContent(
      'Not for this installation: Choose an installation at the top first.',
    );
    fireEvent.change(select, { target: { value: fabric.id } });
    expect(
      await within(article).findByRole('button', { name: 'Add \u20680.6.0\u2069 to installation' }),
    ).toBeEnabled();
    expect(
      within(article).getByRole('switch', { name: 'Only for “\u2068Modded\u2069”' }),
    ).toBeVisible();
  });

  it('lists what a version depends on, and adds or opens those projects', async () => {
    const API = 'p-api';
    const INDIUM = 'p-indium';
    const none = { versionId: null, icon: null, sourcePage: null };
    const needs: ModsVersion = {
      ...version,
      dependencies: [
        { ...none, kind: 'required', projectId: API, title: 'Fabric API', slug: 'fabric-api' },
        {
          ...none,
          kind: 'optional',
          projectId: INDIUM,
          title: 'Indium',
          slug: 'indium',
          icon: 'https://tracker.example/indium.png',
        },
        {
          ...none,
          kind: 'optional',
          projectId: null,
          title: null,
          slug: 'continuity',
          sourcePage: 'https://modrinth.com/project/continuity',
        },
        {
          ...none,
          kind: 'optional',
          projectId: null,
          title: null,
          slug: 'elsewhere',
          sourcePage: 'http://evil.example/x',
        },
        { ...none, kind: 'incompatible', projectId: 'p-of', title: 'OptiFabric', slug: 'of' },
        { ...none, kind: 'embedded', projectId: 'p-emb', title: 'Inside', slug: 'inside' },
        { ...none, kind: 'required', projectId: API, title: 'Fabric API', slug: 'fabric-api' },
      ],
    };
    const calls = setup({
      mods_versions: (args) =>
        args.project === INDIUM ? [{ ...version, id: 'v-indium', projectId: INDIUM }] : [needs],
      mods_project: (args) =>
        args.project === INDIUM
          ? { ...project, id: INDIUM, slug: 'indium', title: 'Indium' }
          : project,
      mods_content: () => ({ ...NOTHING, items: [file(API, 'v-api', 'mods/fabric-api.jar')] }),
    });
    const article = await openSodium();
    const deps = await within(article).findByRole('region', { name: 'Dependencies' });
    const rows = within(deps).getAllByRole('listitem');
    // Each starts with its icon's letter.
    expect(rows.map((row) => row.textContent)).toEqual([
      'FFabric APIRequiredIn the installation',
      'IIndiumOptionalAdd',
      'CcontinuityOptionalAdd to catalog',
      'EelsewhereOptional',
      'OOptiFabricDoesn’t work with it',
    ]);
    // Only the catalog's own pictures are drawn: Indium's icon is a letter.
    expect(document.querySelector('img[src^="https://tracker.example"]')).toBeNull();

    fireEvent.click(
      within(deps).getByRole('button', { name: 'Add \u2068continuity\u2069 to the catalog' }),
    );
    const asked = await screen.findByRole('dialog', { name: 'Add to the catalog' });
    expect(within(asked).getByRole('textbox')).toHaveValue(
      'https://modrinth.com/project/continuity',
    );
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    fireEvent.click(within(deps).getByRole('button', { name: 'Add ⁨Indium⁩' }));
    const adding = await screen.findByRole('dialog', { name: 'Add Indium to Modded' });
    expect(named('mods_versions', calls).at(-1)?.args).toEqual({
      project: INDIUM,
      game: null,
      loader: null,
    });
    // Drawn after an answer, outside the test's own steps: Escape once it listens, which
    // is when it has taken the focus.
    await waitFor(() => {
      expect(adding.contains(document.activeElement)).toBe(true);
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    fireEvent.click(within(deps).getByRole('button', { name: 'Indium' }));
    expect(await screen.findByRole('article', { name: 'Indium' })).toBeVisible();
    expect(named('mods_project', calls).at(-1)?.args).toEqual({ project: INDIUM, lang: null });
  });

  it('lists similar projects for the installation and opens one', async () => {
    const first = page.hits[0];
    if (first === undefined) throw new Error('the fixture changed');
    const lithium: ModsHit = {
      ...first,
      id: 'p-lith',
      slug: 'lithium',
      title: 'Lithium',
      summary: 'Logic',
    };
    const calls = setup({
      ...fresh,
      // The project itself is left out if the catalog sends it.
      mods_similar: () => [lithium, first],
      mods_project: (args) =>
        args.project === 'p-lith' ? { ...project, id: 'p-lith', title: 'Lithium' } : project,
    });
    const article = await openSodium();
    const similar = await within(article).findByRole('region', { name: 'Similar' });
    expect(within(similar).getAllByRole('listitem')).toHaveLength(1);
    expect(within(similar).getByText('Logic')).toBeVisible();
    expect(named('mods_similar', calls)[0]?.args).toEqual({
      project: PROJECT,
      game: '1.21.1',
      loader: 'fabric',
    });
    fireEvent.click(within(similar).getByRole('button', { name: 'Open ⁨Lithium⁩' }));
    expect(await screen.findByRole('article', { name: 'Lithium' })).toBeVisible();
    expect(named('mods_project', calls).at(-1)?.args).toEqual({ project: 'p-lith', lang: null });
  });

  it('draws only the catalog’s pictures and shows them at full size from the keyboard', async () => {
    const ours = (n: number) => `https://files-mods.lapi.sh/i/${String(n).repeat(64)}.png`;
    setup({
      ...fresh,
      mods_project: () => ({
        ...project,
        gallery: [
          { url: ours(1), thumb: ours(2), title: 'Caves', description: 'A cave' },
          { url: 'https://cdn.example/x.png', thumb: null, title: 'Theirs', description: '' },
          { url: ours(3), thumb: null, title: '', description: '' },
        ],
      }),
    });
    const article = await openSodium();
    const strip = within(article).getByRole('list', { name: 'Pictures' });
    const thumbs = within(strip).getAllByRole('button');
    expect(thumbs.map((b) => b.getAttribute('aria-label'))).toEqual([
      'Picture 1 of 2: Caves',
      'Picture 2 of 2',
    ]);
    expect(document.querySelector('img[src^="https://cdn.example"]')).toBeNull();
    const first = thumbs[0] as HTMLElement;
    first.focus();
    fireEvent.click(first);
    const dialog = await screen.findByRole('dialog', { name: 'Caves' });
    expect(within(dialog).getByRole('img', { name: 'A cave' })).toHaveAttribute('src', ours(1));
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    const next = await screen.findByRole('dialog', { name: 'Picture 2 of 2' });
    expect(within(next).getByRole('img')).toHaveAttribute('src', ours(3));
    fireEvent.keyDown(window, { key: 'ArrowRight' });
    expect(await screen.findByRole('dialog', { name: 'Caves' })).toBeVisible();
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    // Back where it was opened from.
    expect(first).toHaveFocus();
  });

  it('shortens a long description until the player asks for all of it', async () => {
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(900);
    vi.spyOn(Element.prototype, 'clientHeight', 'get').mockReturnValue(240);
    setup(fresh);
    const article = await openSodium();
    const toggle = await within(article).findByRole('button', { name: 'Show all' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(toggle).toHaveTextContent('Show less');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    // A link further down takes the focus: the text opens to show it.
    fireEvent.focus(within(article).getByRole('link', { name: 'wiki' }));
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
  });

  it('pages the versions inside their panel as its end comes near', async () => {
    const many = Array.from({ length: 60 }, (_, n) => ({
      ...version,
      id: `v-${String(n)}`,
      number: `0.${String(n)}`,
      published: 1_760_000_000 - n,
      games: ['1.20.1'],
    }));
    class Watcher {
      callback: IntersectionObserverCallback;
      options: IntersectionObserverInit | undefined;
      constructor(callback: IntersectionObserverCallback, options?: IntersectionObserverInit) {
        this.callback = callback;
        this.options = options;
        watchers.push(this);
      }
      observe() {
        queueMicrotask(() => {
          this.callback(
            [{ isIntersecting: true }] as IntersectionObserverEntry[],
            this as unknown as IntersectionObserver,
          );
        });
      }
      disconnect() {
        // Nothing to let go.
      }
    }
    const watchers: Watcher[] = [];
    vi.stubGlobal('IntersectionObserver', Watcher);
    const calls = setup({ ...fresh, mods_versions: () => many });
    const article = await openSodium();
    await waitFor(
      () => {
        expect(within(article).getAllByRole('rowheader')).toHaveLength(60);
      },
      { timeout: 5000 },
    );
    const tables = named('mods_versions_page', calls)
      .map((c) => c.args.query as ModsVersionsQuery)
      .filter((q) => q.limit === 50);
    expect(tables.map((q) => q.offset)).toEqual([0, 50]);
    // Watched inside the panel's own scroll, not the page's.
    expect(watchers[0]?.options?.root).toBe(
      within(article).getByRole('region', { name: 'List of versions' }),
    );
    expect(within(article).getByRole('status', { name: '' })).toBeDefined();
  });

  it('offers the next versions by a button where nothing watches the scroll', async () => {
    const many = Array.from({ length: 55 }, (_, n) => ({
      ...version,
      id: `v-${String(n)}`,
      number: `0.${String(n)}`,
      games: ['1.20.1'],
    }));
    setup({ ...fresh, mods_versions: () => many });
    const article = await openSodium();
    fireEvent.click(await within(article).findByRole('button', { name: 'Load more versions' }));
    await waitFor(() => {
      expect(within(article).getAllByRole('rowheader')).toHaveLength(55);
    });
    expect(within(article).queryByRole('button', { name: 'Load more versions' })).toBeNull();
  });

  it('keeps the answer for the filters chosen last', async () => {
    const later: (() => void)[] = [];
    const two = [
      { ...version, id: 'v-a', number: '0.1', games: ['1.20.1'] },
      { ...version, id: 'v-b', number: '0.2', games: ['1.19.2'] },
    ];
    setup({
      ...fresh,
      mods_versions_page: (args) => {
        const query = args.query as ModsVersionsQuery;
        // The first page for all versions comes after the one for 1.20.1.
        if (query.limit === 50 && query.game === null) {
          return new Promise((resolve) => {
            later.push(() => {
              resolve(pageFrom(two, query));
            });
          });
        }
        return pageFrom(two, query);
      },
    });
    const article = await openSodium();
    fireEvent.change(await within(article).findByLabelText('Game version'), {
      target: { value: '1.20.1' },
    });
    await waitFor(() => {
      expect(
        within(article)
          .getAllByRole('rowheader')
          .map((c) => c.textContent),
      ).toEqual(['0.1']);
    });
    expect(later).toHaveLength(1);
    later[0]?.();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(
      within(article)
        .getAllByRole('rowheader')
        .map((c) => c.textContent),
    ).toEqual(['0.1']);
  });

  it('tries the project and its versions again after they failed', async () => {
    let failProject = true;
    let failVersions = true;
    setup({
      ...fresh,
      mods_project: () => {
        if (failProject) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'NETWORK_UNAVAILABLE', message: 'The catalog is not reachable.' };
        }
        return project;
      },
      mods_versions_page: (args) => {
        if (failVersions) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'NETWORK_UNAVAILABLE', message: 'The catalog is not reachable.' };
        }
        return pageFrom([version], args.query as ModsVersionsQuery);
      },
    });
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    expect(await screen.findByText('The catalog is not reachable.')).toBeVisible();
    failProject = false;
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    const article = await screen.findByRole('article', { name: 'Sodium' });
    const versions = await versionsPanel(article);
    expect(await within(versions).findByText('Couldn’t load the versions.')).toBeVisible();
    // The card cannot offer a version either, and says why.
    expect(within(article).getByRole('button', { name: 'Add to installation' })).toBeDisabled();
    failVersions = false;
    fireEvent.click(within(versions).getByRole('button', { name: 'Try again' }));
    expect(await within(article).findByRole('rowheader', { name: /0\.6\.0/ })).toBeVisible();
    expect(
      within(article).getByRole('button', { name: 'Add ⁨0.6.0⁩ to installation' }),
    ).toBeEnabled();
  });

  it('shows what is new in a version and saves it to the catalog', async () => {
    const calls = setup({
      ...fresh,
      mods_version: () => ({
        ...version,
        changelog: [{ k: 'p', c: [{ k: 'text', text: 'Faster chunks' }] }],
      }),
    });
    const article = await openSodium();
    const open = await within(article).findByRole('button', {
      name: 'What’s new in ⁨0.6.0⁩',
    });
    open.focus();
    fireEvent.click(open);
    const dialog = await screen.findByRole('dialog', { name: 'What’s new in ⁨0.6.0⁩' });
    expect(await within(dialog).findByText('Faster chunks')).toBeVisible();
    expect(within(dialog).getByText('sodium.jar')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save to catalog' }));
    expect(await within(dialog).findByText('The catalog is saving this version.')).toBeVisible();
    expect(named('mods_fetch_version', calls)[0]?.args).toEqual({ version: VERSION });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(open).toHaveFocus();
  });

  it('starts with a mod’s data pack versions when opened from the data packs', async () => {
    const pack: ModsVersion = { ...version, id: 'v-pack', number: '2.0-dp', loaders: ['datapack'] };
    const calls = setup({ ...fresh, mods_versions: () => [version, pack] }, 'datapack');
    const article = await openSodium();
    expect(
      await within(article).findByRole('button', {
        name: 'Add \u20682.0-dp\u2069 to installation',
      }),
    ).toBeEnabled();
    const loaders = await within(article).findByRole('group', { name: 'Loader' });
    expect(within(loaders).getByRole('button', { name: 'Data pack' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    await waitFor(() => {
      expect(
        named('mods_versions_page', calls).some(
          (c) => (c.args.query as ModsVersionsQuery).loader === 'datapack',
        ),
      ).toBe(true);
    });
  });

  it('offers no install of a modpack without an archive', async () => {
    setup(
      {
        ...fresh,
        mods_project: () => ({ ...project, kind: 'modpack', title: 'Pack' }),
        mods_versions: () => [{ ...version, files: [] }],
      },
      'modpack',
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Pack' });
    expect(await within(article).findByRole('button', { name: 'Install' })).toBeDisabled();
    expect(within(article).queryByRole('switch')).toBeNull();
  });
  it('keeps a newer installed beta rather than go back to the newest release', async () => {
    const beta: ModsVersion = {
      ...version,
      id: 'v-beta',
      number: '0.7.0-beta',
      channel: 'beta',
      published: 1_770_000_000,
    };
    setup({
      mods_versions: () => [beta, version],
      mods_content: () => ({ ...NOTHING, items: [file(PROJECT, 'v-beta', 'mods/sodium-b.jar')] }),
    });
    const article = await openSodium();
    // Add takes the newest release; the newer beta stays.
    expect(
      await within(article).findByText(
        'Already in “\u2068Modded\u2069”: version \u20680.7.0-beta\u2069.',
      ),
    ).toBeVisible();
    expect(within(article).queryByRole('button', { name: /^Update to/ })).toBeNull();
  });

  it('compares the dates of an installed version Add’s list has not got', async () => {
    const elsewhere = (published: number): ModsVersion => ({
      ...version,
      id: 'v-other',
      number: '2.0',
      games: ['1.21.2'],
      published,
    });
    for (const [published, fails, expected] of [
      [1_770_000_000, false, 'Already in “⁨Modded⁩”: version ⁨2.0⁩.'],
      [1_750_000_000, false, 'Update to ⁨0.6.0⁩'],
      // Unread, what is there stays.
      [1_750_000_000, true, 'Already in “⁨Modded⁩”: version ⁨2.0⁩.'],
    ] as const) {
      const calls = setup({
        mods_versions: () => [version],
        mods_content: () => ({
          ...NOTHING,
          items: [{ ...file(PROJECT, 'v-other', 'mods/sodium-2.jar'), versionNumber: '2.0' }],
        }),
        mods_version: () => {
          if (fails) {
            // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
            throw { code: 'NETWORK_UNAVAILABLE', message: 'The catalog is not reachable.' };
          }
          return elsewhere(published);
        },
      });
      const article = await openSodium();
      expect(await within(article).findByText(expected)).toBeVisible();
      expect(named('mods_version', calls)[0]?.args).toEqual({ version: 'v-other' });
      cleanup();
    }
  });

  it('lists what the installed version needs, not another loader’s build', async () => {
    const none = { versionId: null, icon: null, sourcePage: null };
    const neo: ModsVersion = {
      ...version,
      id: 'v-neo',
      number: '0.6.0-neoforge',
      loaders: ['neoforge'],
      published: version.published + 60,
      dependencies: [
        { ...none, kind: 'required', projectId: 'p-kff', title: 'Kotlin for Forge', slug: 'kff' },
      ],
    };
    const own: ModsVersion = {
      ...version,
      dependencies: [
        { ...none, kind: 'required', projectId: 'p-api', title: 'Fabric API', slug: 'fabric-api' },
      ],
    };
    // The default installation holds 0.6.0 for Fabric.
    setup({ mods_versions: () => [neo, own] });
    const article = await openSodium();
    expect(
      await within(article).findByText(
        'Already in “\u2068Modded\u2069”: version \u20680.6.0\u2069.',
      ),
    ).toBeVisible();
    const deps = await within(article).findByRole('region', { name: 'Dependencies' });
    expect(within(deps).getByText('For version ⁨0.6.0⁩')).toBeVisible();
    // Nothing is added now: it is only "Required".
    expect(
      within(deps)
        .getAllByRole('listitem')
        .map((row) => row.textContent),
    ).toEqual(['FFabric APIRequired']);
  });

  it('says a modpack’s versions did not load rather than that it has none', async () => {
    setup(
      {
        ...fresh,
        mods_project: () => ({ ...project, kind: 'modpack', title: 'Pack' }),
        mods_versions_page: (args) => {
          if ((args.query as ModsVersionsQuery).limit === 1) {
            return pageFrom([version], args.query as ModsVersionsQuery);
          }
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'NETWORK_UNAVAILABLE', message: 'The catalog is not reachable.' };
        },
      },
      'modpack',
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Sodium/ }));
    const article = await screen.findByRole('article', { name: 'Pack' });
    const card = within(article).getByRole('region', { name: 'Pack' });
    expect(await within(card).findByText('Couldn’t load the versions.')).toBeVisible();
    expect(within(card).getByRole('button', { name: 'Install' })).toBeDisabled();
    expect(within(card).queryByText('No versions yet.')).toBeNull();
  });

  it('watches the end of the versions once the ones for the installation come', async () => {
    const many = Array.from({ length: 60 }, (_, n) => ({
      ...version,
      id: `v-${String(n)}`,
      number: `0.${String(n)}`,
      published: 1_760_000_000 - n,
      games: ['1.20.1'],
    }));
    const watched: Element[] = [];
    class Watcher {
      callback: IntersectionObserverCallback;
      constructor(callback: IntersectionObserverCallback) {
        this.callback = callback;
      }
      observe(target: Element) {
        watched.push(target);
        queueMicrotask(() => {
          if (!target.isConnected) return;
          this.callback(
            [{ isIntersecting: true }] as IntersectionObserverEntry[],
            this as unknown as IntersectionObserver,
          );
        });
      }
      disconnect() {
        // Nothing to let go.
      }
    }
    vi.stubGlobal('IntersectionObserver', Watcher);
    const later: (() => void)[] = [];
    setup({
      ...fresh,
      mods_versions: () => many,
      mods_versions_page: (args) => {
        const query = args.query as ModsVersionsQuery;
        // Add's list comes after the table's first page.
        if (query.limit === 100) {
          return new Promise((resolve) => {
            later.push(() => {
              resolve(pageFrom(many, query));
            });
          });
        }
        return pageFrom(many, query);
      },
    });
    const article = await openSodium();
    await waitFor(() => {
      expect(later).toHaveLength(1);
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    later[0]?.();
    await waitFor(
      () => {
        expect(within(article).getAllByRole('rowheader')).toHaveLength(60);
      },
      { timeout: 5000 },
    );
    expect(watched.some((target) => target.isConnected)).toBe(true);
  });

  it('keeps the description’s toggle after it changed size while open', async () => {
    const observers = new Set<() => void>();
    class Sizes {
      callback: () => void;
      constructor(callback: () => void) {
        this.callback = callback;
      }
      observe() {
        observers.add(this.callback);
      }
      disconnect() {
        observers.delete(this.callback);
      }
    }
    vi.stubGlobal('ResizeObserver', Sizes);
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(900);
    // The shortened box is 240 high; open, it is as high as the text.
    vi.spyOn(Element.prototype, 'clientHeight', 'get').mockImplementation(function (this: Element) {
      return this.className.includes('short') ? 240 : 900;
    });
    setup(fresh);
    const article = await openSodium();
    fireEvent.click(await within(article).findByRole('button', { name: 'Show all' }));
    // A picture in it loads.
    for (const callback of observers) callback();
    await new Promise((resolve) => setTimeout(resolve, 50));
    fireEvent.click(within(article).getByRole('button', { name: 'Show less' }));
    expect(await within(article).findByRole('button', { name: 'Show all' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
  });

  it('keeps the focus on the picture buttons while stepping through them', async () => {
    const ours = (n: number) => `https://files-mods.lapi.sh/i/${String(n).repeat(64)}.png`;
    setup({
      ...fresh,
      mods_project: () => ({
        ...project,
        gallery: [1, 2, 3].map((n) => ({ url: ours(n), thumb: null, title: '', description: '' })),
      }),
    });
    const article = await openSodium();
    const strip = within(article).getByRole('list', { name: 'Pictures' });
    fireEvent.click(within(strip).getAllByRole('button')[0] as HTMLElement);
    const dialog = await screen.findByRole('dialog', { name: 'Picture 1 of 3' });
    const next = within(dialog).getByRole('button', { name: 'Next picture' });
    next.focus();
    fireEvent.click(next);
    expect(await screen.findByRole('dialog', { name: 'Picture 2 of 3' })).toBeVisible();
    expect(next).toHaveFocus();
    fireEvent.click(next);
    expect(await screen.findByRole('dialog', { name: 'Picture 3 of 3' })).toBeVisible();
  });

  it('closes only the dialog on top with Escape', async () => {
    // What the installation holds comes while both dialogs are open.
    let held: (view: ContentView) => void = () => undefined;
    setup({
      mods_content: () =>
        new Promise((resolve) => {
          held = resolve;
        }),
      mods_version: () => ({
        ...version,
        changelog: [
          {
            k: 'p',
            c: [{ k: 'a', href: 'https://example.com/notes', c: [{ k: 'text', text: 'notes' }] }],
          },
        ],
      }),
    });
    const article = await openSodium();
    fireEvent.click(
      await within(article).findByRole('button', { name: 'What’s new in \u20680.6.0\u2069' }),
    );
    const details = await screen.findByRole('dialog', { name: 'What’s new in ⁨0.6.0⁩' });
    fireEvent.click(await within(details).findByRole('link', { name: 'notes' }));
    const confirm = await screen.findByRole('dialog', { name: 'Open this link?' });
    await waitFor(() => {
      expect(confirm.contains(document.activeElement)).toBe(true);
    });
    // The page under them draws again: the dialog under the prompt keeps off the focus.
    held(NOTHING);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(confirm.contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Open this link?' })).toBeNull();
    });
    expect(screen.getByRole('dialog', { name: 'What’s new in ⁨0.6.0⁩' })).toBeVisible();
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
  });

  it('lets go of "Only for" when no installation is chosen', async () => {
    setup({ ...fresh, mods_versions: () => [{ ...version, games: ['1.20.1'] }] });
    const article = await openSodium();
    const versions = await versionsPanel(article);
    fireEvent.click(
      await within(versions).findByRole('switch', { name: 'Only for “\u2068Modded\u2069”' }),
    );
    expect(
      await within(versions).findByText('No version here fits “\u2068Modded\u2069”.'),
    ).toBeVisible();
    fireEvent.change(screen.getByLabelText('Installation'), { target: { value: '' } });
    expect(await within(article).findByRole('rowheader', { name: /0\.6\.0/ })).toBeVisible();
    expect(within(article).queryByText(/No version here fits/)).toBeNull();
  });

  it('adds a mod’s data pack next to the mod, and its dependencies as mods', async () => {
    const INDIUM = 'p-indium';
    const pack: ModsVersion = {
      ...version,
      id: 'v-pack',
      number: '2.0-dp',
      loaders: ['datapack'],
      dependencies: [
        {
          kind: 'optional',
          projectId: INDIUM,
          versionId: null,
          title: 'Indium',
          slug: 'indium',
          icon: null,
          sourcePage: null,
        },
      ],
    };
    // The default installation holds the mod's own 0.6.0 jar.
    setup(
      {
        mods_versions: (args) =>
          args.project === INDIUM
            ? [{ ...version, id: 'v-indium', projectId: INDIUM }]
            : [version, pack],
      },
      'datapack',
    );
    const article = await openSodium();
    expect(
      await within(article).findByRole('button', {
        name: 'Add \u20682.0-dp\u2069 to installation',
      }),
    ).toBeEnabled();
    expect(within(article).queryByText(/^In “⁨Modded⁩”/)).toBeNull();
    const deps = await within(article).findByRole('region', { name: 'Dependencies' });
    fireEvent.click(within(deps).getByRole('button', { name: 'Add ⁨Indium⁩' }));
    expect(await screen.findByRole('dialog', { name: 'Add Indium to Modded' })).toBeVisible();
  });

  it('keeps the offer for the installation chosen last', async () => {
    const older = instanceFixture({
      id: '0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f9',
      displayName: 'Older',
      versionId: '1.20.1',
      loader: { kind: 'fabric', version: '0.16.14' },
    });
    const two = [version, { ...version, id: 'v-old', number: '0.5.0', games: ['1.20.1'] }];
    const later: (() => void)[] = [];
    setup(
      {
        ...fresh,
        mods_versions: () => two,
        mods_versions_page: (args) => {
          const query = args.query as ModsVersionsQuery;
          // Add's list for the first installation comes last.
          if (query.limit === 100 && query.game === '1.21.1') {
            return new Promise((resolve) => {
              later.push(() => {
                resolve(pageFrom(two, query));
              });
            });
          }
          return pageFrom(two, query);
        },
      },
      'mod',
      fabric.id,
      [fabric, older],
    );
    const article = await openSodium();
    await waitFor(() => {
      expect(later).toHaveLength(1);
    });
    fireEvent.change(screen.getByLabelText('Installation'), { target: { value: older.id } });
    expect(
      await within(article).findByRole('button', { name: 'Add ⁨0.5.0⁩ to installation' }),
    ).toBeEnabled();
    later[0]?.();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(
      within(article).getByRole('button', { name: 'Add ⁨0.5.0⁩ to installation' }),
    ).toBeEnabled();
  });

  it('tries the list of versions again, and its next page', async () => {
    const many = Array.from({ length: 55 }, (_, n) => ({
      ...version,
      id: `v-${String(n)}`,
      number: `0.${String(n)}`,
      games: ['1.20.1'],
    }));
    let failFirst = true;
    let failNext = true;
    setup({
      ...fresh,
      mods_versions: () => many,
      mods_versions_page: (args) => {
        const query = args.query as ModsVersionsQuery;
        if (query.limit === 50 && (query.offset === 0 ? failFirst : failNext)) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'NETWORK_UNAVAILABLE', message: 'The catalog is not reachable.' };
        }
        return pageFrom(many, query);
      },
    });
    const article = await openSodium();
    const versions = await versionsPanel(article);
    expect(await within(versions).findByText('Couldn’t load the versions.')).toBeVisible();
    failFirst = false;
    fireEvent.click(within(versions).getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(within(versions).getAllByRole('rowheader')).toHaveLength(50);
    });
    fireEvent.click(within(versions).getByRole('button', { name: 'Load more versions' }));
    expect(await within(versions).findByText('Couldn’t load more versions.')).toBeVisible();
    failNext = false;
    fireEvent.click(within(versions).getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(within(versions).getAllByRole('rowheader')).toHaveLength(55);
    });
  });
  it('moves the focus into a dialog once its controls come', async () => {
    let answer: (plan: ModsPlan) => void = () => undefined;
    setup({
      ...fresh,
      mods_plan: () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    });
    const article = await openSodium();
    const add = await within(article).findByRole('button', {
      name: 'Add \u20680.6.0\u2069 to installation',
    });
    add.focus();
    fireEvent.click(add);
    const dialog = await screen.findByRole('dialog', { name: 'Add Sodium to Modded' });
    // Nothing to press while the plan is worked out: the dialog holds the focus.
    await waitFor(() => {
      expect(dialog).toHaveFocus();
    });
    answer(plan);
    await waitFor(() => {
      expect(within(dialog).getByRole('button', { name: 'Install' })).toBeEnabled();
    });
    await waitFor(() => {
      expect(dialog.contains(document.activeElement) && document.activeElement !== dialog).toBe(
        true,
      );
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(add).toHaveFocus();
  });
});

describe('Favourites', () => {
  const FOLDER = '00000000-0000-4000-8000-0000000000f1';
  const favs = (projects: string[], more: { codes?: unknown[]; follows?: string[] } = {}) => ({
    folders: [{ id: FOLDER, name: 'Speed', about: '', projects }],
    notes: { [PROJECT]: 'take with Lithium' },
    codes: more.codes ?? [],
    follows: more.follows ?? [],
    signedIn: true,
    waiting: 0,
  });
  const card = { ...page.hits[0], fit: { versionId: VERSION, number: '0.6.0' }, installed: false };

  afterEach(async () => {
    cleanup();
    const store = await import('./favs/store');
    const ui = await import('./favs/ui');
    const friends = await import('./favs/friends');
    store.forgetFavs();
    ui.forgetFavsUi();
    friends.forgetShared();
    try {
      window.localStorage.clear();
    } catch {
      // No storage: nothing to clear.
    }
  });

  it('saves a project into a new folder with one press of its bookmark', async () => {
    const empty = { folders: [], notes: {}, signedIn: false, waiting: 0 };
    let sent: unknown[] = [];
    const calls = setup({
      mods_favs: () => empty,
      mods_favs_change: (args) => {
        sent = args.ops as unknown[];
        return favs([PROJECT]);
      },
    });
    fireEvent.click(
      await screen.findByRole('button', { name: /^Save \u2068?Sodium\u2069? to favourites$/ }),
    );
    expect(await screen.findByText('Sodium saved to “Favourites”')).toBeVisible();
    expect(sent).toEqual([
      { op: 'folder', id: expect.any(String) as string, name: 'Favourites', about: '' },
      { op: 'add', folder: expect.any(String) as string, project: PROJECT },
    ]);
    expect(named('mods_favs_change', calls)).toHaveLength(1);
    // Saved: the bookmark now opens its folders and note instead of saving again.
    fireEvent.click(
      await screen.findByRole('button', {
        name: /^\u2068?Sodium\u2069? is in your favourites\. Change its folders$/,
      }),
    );
    expect(await screen.findByRole('dialog', { name: 'Save Sodium to' })).toBeVisible();
    expect(named('mods_favs_change', calls)).toHaveLength(1);
  });

  it('saves into the folder there is when pressed while the folders are still read', async () => {
    let answer: (value: unknown) => void = () => undefined;
    const read = new Promise((resolve) => {
      answer = resolve;
    });
    let sent: unknown[] = [];
    setup({
      mods_favs: () => read,
      mods_favs_change: (args) => {
        sent = args.ops as unknown[];
        return favs(['other', PROJECT]);
      },
    });
    fireEvent.click(
      await screen.findByRole('button', { name: /^Save \u2068?Sodium\u2069? to favourites$/ }),
    );
    answer(favs(['other']));
    expect(await screen.findByText('Sodium saved to “Speed”')).toBeVisible();
    expect(sent).toEqual([{ op: 'add', folder: FOLDER, project: PROJECT }]);
  });

  it('lists a folder with what fits the installation, and installs one row', async () => {
    const calls = setup(
      {
        mods_favs: () => favs([PROJECT]),
        mods_fav_cards: () => ({ cards: [card], gone: [] }),
      },
      'favourites',
    );
    expect(await screen.findByText('Fits · 0.6.0')).toBeVisible();
    expect(screen.getByText('take with Lithium')).toBeVisible();
    expect(named('mods_fav_cards', calls)[0]?.args).toMatchObject({
      projects: [PROJECT],
      instanceId: fabric.id,
    });
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    expect(await screen.findByRole('dialog', { name: 'Add Sodium to Modded' })).toBeVisible();
    await waitFor(() => {
      expect(named('mods_plan', calls).length).toBeGreaterThan(0);
    });
  });

  it('plans the fitting ones together and names a refusal it does not know as failed', async () => {
    const calls = setup(
      {
        mods_favs: () => favs([PROJECT]),
        mods_fav_cards: () => ({ cards: [card], gone: [] }),
        mods_fav_plan: () => ({
          items: [
            {
              projectId: PROJECT,
              title: 'Sodium',
              number: '0.6.0',
              icon: null,
              neededBy: null,
            },
          ],
          needed: [],
          refused: [{ title: '<b>Junk</b>', reason: 'noVersion' }],
          totalBytes: 1024,
          approval: null,
        }),
      },
      'favourites',
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Install compatible · 1' }));
    const dialog = await screen.findByRole('dialog', { name: 'Install into “Modded”' });
    expect(await within(dialog).findByText('To install')).toBeVisible();
    // Text from the catalog stays text; a reason code that is not a sentence reads as failed.
    expect(within(dialog).getByText('<b>Junk</b>')).toBeVisible();
    expect(dialog.querySelector('b')).toBeNull();
    expect(named('mods_fav_plan', calls)[0]?.args).toMatchObject({
      payload: {
        instanceId: fabric.id,
        picks: [{ projectId: PROJECT, versionId: VERSION, title: 'Sodium' }],
      },
    });
  });

  it('shares a folder by a code, with notes only when asked, and deletes the code', async () => {
    const CODE = 'F4QK7MZR';
    let shareCalls: Record<string, unknown>[] = [];
    let current = favs([PROJECT]);
    const calls = setup(
      {
        mods_favs: () => current,
        mods_fav_cards: () => ({ cards: [card], gone: [] }),
        mods_fav_share: (args) => {
          shareCalls = [...shareCalls, args];
          current = favs([PROJECT], {
            codes: [{ code: CODE, folder: FOLDER, notes: args.notes === true }],
          });
          return current;
        },
        mods_fav_unshare: () => {
          current = favs([PROJECT]);
          return current;
        },
      },
      'favourites',
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Speed/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Share' }));
    const dialog = await screen.findByRole('dialog', { name: 'Share “Speed”' });
    expect(await within(dialog).findByText('F4QK-7MZR')).toBeVisible();
    expect(shareCalls).toEqual([{ folder: FOLDER, notes: false }]);
    fireEvent.click(within(dialog).getByRole('switch', { name: 'Show my notes' }));
    await waitFor(() => {
      expect(shareCalls).toEqual([
        { folder: FOLDER, notes: false },
        { folder: FOLDER, notes: true },
      ]);
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete code' }));
    expect(await within(dialog).findByText('Code deleted. It won’t work anymore.')).toBeVisible();
    expect(named('mods_fav_unshare', calls)[0]?.args).toEqual({ code: CODE });
  });

  it('does not recreate a share code after deleting an already-existing one', async () => {
    const CODE = 'F4QK7MZR';
    let current = favs([PROJECT], {
      codes: [{ code: CODE, folder: FOLDER, notes: false }],
    });
    const calls = setup(
      {
        mods_favs: () => current,
        mods_fav_cards: () => ({ cards: [card], gone: [] }),
        mods_fav_share: () => {
          current = favs([PROJECT], {
            codes: [{ code: 'NEWC2345', folder: FOLDER, notes: false }],
          });
          return current;
        },
        mods_fav_unshare: () => {
          current = favs([PROJECT]);
          return current;
        },
      },
      'favourites',
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Speed/ }));
    fireEvent.click(await screen.findByRole('button', { name: /^Share/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Share “Speed”' });
    expect(await within(dialog).findByText('F4QK-7MZR')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete code' }));
    expect(await within(dialog).findByText('Code deleted. It won’t work anymore.')).toBeVisible();
    expect(named('mods_fav_unshare', calls)).toHaveLength(1);
    expect(named('mods_fav_share', calls)).toHaveLength(0);
  });

  it('opens a friend’s folder by its code and follows it', async () => {
    const CODE = 'F4QK7MZR';
    let current = favs([PROJECT]);
    const friendFolder = {
      code: CODE,
      name: '<b>Their</b> mods',
      about: 'for <i>evenings</i>',
      projects: [PROJECT],
      notes: {},
    };
    const calls = setup(
      {
        mods_favs: () => current,
        mods_shared: () => {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
          throw { code: 'INVALID_INPUT', message: 'There is no pack with this code.' };
        },
        mods_fav_shared: () => friendFolder,
        mods_fav_cards: () => ({ cards: [card], gone: [] }),
        mods_favs_change: (args) => {
          expect(args.ops).toEqual([{ op: 'follow', code: CODE }]);
          current = favs([PROJECT], { follows: [CODE] });
          return current;
        },
      },
      'favourites',
    );
    await fromCatalogMenu('Pack code');
    const dialog = await screen.findByRole('dialog', { name: 'Install a pack by code' });
    fireEvent.change(within(dialog).getByLabelText('Code'), { target: { value: 'f4qk-7mzr' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Find' }));
    // The folder's words stay text.
    expect(await within(dialog).findByText('Folder “<b>Their</b> mods”')).toBeVisible();
    expect(dialog.querySelector('b, i')).toBeNull();
    expect(await within(dialog).findByText(/Sodium/)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Follow' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Install a pack by code' })).toBeNull();
    });
    // The friend's folder is shown, read-only, among "From friends".
    expect(await screen.findByRole('heading', { name: '<b>Their</b> mods' })).toBeVisible();
    expect(screen.getByText('A friend’s folder: it updates when they change it')).toBeVisible();
    expect(screen.getByRole('heading', { name: 'From friends' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Share' })).toBeNull();
    expect(named('mods_favs_change', calls)).toHaveLength(1);
  });

  it('waits for a version with the bell and shows what came out in Awaited versions', async () => {
    const wait = { project: PROJECT, game: '1.21.1', loader: 'fabric' };
    let current: ReturnType<typeof favs> & { waits: (typeof wait)[] } = {
      ...favs([PROJECT]),
      waits: [],
    };
    let sent: unknown[] = [];
    const calls = setup(
      {
        mods_favs: () => current,
        mods_fav_cards: () => ({ cards: [{ ...card, fit: null }], gone: [] }),
        mods_favs_change: (args) => {
          sent = args.ops as unknown[];
          const op = sent[0] as { op: string };
          current = { ...current, waits: op.op === 'wait' ? [wait] : [] };
          return current;
        },
        mods_fav_waits: () => [
          {
            ...wait,
            versionId: VERSION,
            number: '0.7.0',
            title: 'Sodium',
            kind: 'mod',
            icon: null,
          },
        ],
      },
      'favourites',
    );
    expect(await screen.findByText('No version for 1.21.1 Fabric')).toBeVisible();
    const bell = screen.getByRole('button', { name: 'Notify me when it’s out' });
    expect(bell).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(bell);
    await waitFor(() => {
      expect(sent).toEqual([{ op: 'wait', ...wait }]);
    });
    expect(
      await screen.findByText(
        /^The launcher will let you know when \u2068?Sodium\u2069? is out for \u2068?1\.21\.1 Fabric\u2069?$/,
      ),
    ).toBeVisible();
    // The folder of what is waited for: the catalog is asked now, for all of them at once.
    fireEvent.click(await screen.findByRole('button', { name: /^Waiting for versions/ }));
    expect(
      await screen.findByText(/^Out for \u2068?1\.21\.1 Fabric\u2069? · \u2068?0\.7\.0\u2069?$/),
    ).toBeVisible();
    expect(screen.getByText('1 of 1 out')).toBeVisible();
    expect(named('mods_fav_waits', calls)[0]?.args).toEqual({ fresh: true });
    fireEvent.click(
      screen.getByRole('button', { name: /^Stop waiting for \u2068?1\.21\.1 Fabric\u2069?$/ }),
    );
    await waitFor(() => {
      expect(sent).toEqual([{ op: 'unwait', ...wait }]);
    });
  });

  it('makes a new installation from a folder on its best version and fills it', async () => {
    const MADE = instanceFixture({
      id: '00000000-0000-4000-8000-0000000000c1',
      displayName: 'Speed',
      versionId: '1.21.1',
      loader: { kind: 'fabric', version: '0.16.14' },
    });
    const LITHIUM = '00000000-0000-4000-8000-000000000002';
    const lithium = { ...card, id: LITHIUM, slug: 'lithium', title: 'Lithium', fit: null };
    const queue = contentQueue(() => ({ done: 1, total: 1, paths: ['mods/sodium.jar'] }));
    const calls = setup(
      {
        mods_favs: () => favs([PROJECT, LITHIUM]),
        mods_fav_cards: (args) =>
          args.instanceId === MADE.id
            ? { cards: [card, lithium], gone: [] }
            : { cards: [card, lithium], gone: [] },
        mods_fav_pairs: () => ({
          total: 2,
          pairs: [
            { game: '1.21.1', loader: 'fabric', count: 2, missing: [] },
            { game: '1.21.1', loader: 'neoforge', count: 1, missing: [LITHIUM] },
          ],
        }),
        mods_create_fav_instance: () => MADE,
        mods_fav_plan: () => ({
          items: [
            { projectId: PROJECT, title: 'Sodium', number: '0.6.0', icon: null, neededBy: null },
          ],
          needed: [],
          refused: [],
          totalBytes: 1024,
          approval: null,
        }),
        ...queue.answers,
      },
      'favourites',
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Speed/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'New installation from folder' }));
    const dialog = await screen.findByRole('dialog', {
      name: /^New installation from \u2068?Speed\u2069?$/,
    });
    const best = await within(dialog).findByRole('radio', { name: /1\.21\.1 Fabric.*2 of 2/ });
    expect(best).toBeChecked();
    expect(within(dialog).getByText('best match')).toBeVisible();
    // What a pair lacks is named from the folder's cards.
    expect(within(dialog).getByText(/^No \u2068?Lithium\u2069?$/)).toBeVisible();
    expect(within(dialog).getByLabelText('Installation name')).toHaveValue('Speed');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create and install 2' }));
    await waitFor(() => {
      expect(named('mods_enqueue_content', calls)).toHaveLength(1);
    });
    expect(named('mods_create_fav_instance', calls)[0]?.args).toMatchObject({
      request: {
        payload: { displayName: 'Speed', game: '1.21.1', loader: 'fabric', count: 2, pack: false },
      },
    });
    // The new installation is asked of, then filled without another press.
    expect(named('mods_fav_cards', calls).map((c) => c.args)).toContainEqual(
      expect.objectContaining({ instanceId: MADE.id }),
    );
    // Filled through the queue in "Downloads": the dialog closes at once.
    expect(named('mods_enqueue_content', calls)[0]?.args).toMatchObject({
      request: {
        payload: {
          instanceId: MADE.id,
          work: {
            kind: 'fav_install',
            picks: [{ projectId: PROJECT, versionId: card.fit.versionId, title: 'Sodium' }],
          },
        },
      },
    });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: /^New installation from/ })).toBeNull();
    });
  });

  it('moves a row of a folder by its menu, and only in a folder shown whole', async () => {
    const LITHIUM = '00000000-0000-4000-8000-000000000002';
    const lithium = { ...card, id: LITHIUM, slug: 'lithium', title: 'Lithium' };
    let sent: unknown[] = [];
    let currentOrder = [PROJECT, LITHIUM];
    setup(
      {
        mods_favs: () => favs(currentOrder),
        mods_fav_cards: () => ({ cards: [card, lithium], gone: [] }),
        mods_favs_change: (args) => {
          sent = args.ops as unknown[];
          const op = (args.ops as { op: string; projects?: string[] }[])[0];
          if (op?.op === 'order' && op.projects) currentOrder = op.projects;
          return favs(currentOrder);
        },
      },
      'favourites',
    );
    fireEvent.click(await screen.findByRole('button', { name: /^Speed/ }));
    await screen.findByRole('button', { name: 'Lithium' });
    const rows = screen.getAllByRole('listitem').filter((li) => li.hasAttribute('data-movable'));
    expect(rows).toHaveLength(2);
    // Uses Pointer Events rather than HTML5 draggable so Tauri's native file drop does not eat it.
    expect(rows.every((li) => !li.hasAttribute('draggable'))).toBe(true);
    // Give each row deterministic vertical bounds and drag the first item down past the second.
    const box = (top: number): DOMRect =>
      ({ top, bottom: top + 50, left: 0, right: 400, width: 400, height: 50 }) as DOMRect;
    const [firstRow, secondRow] = rows;
    if (firstRow === undefined || secondRow === undefined) throw new Error('expected two rows');
    firstRow.getBoundingClientRect = () => box(100);
    secondRow.getBoundingClientRect = () => box(150);
    const grip0 = firstRow.querySelector<HTMLElement>('[title="Drag to change the order"]');
    if (grip0 === null) throw new Error('expected top grip');
    fireEvent.pointerDown(grip0, { button: 0, pointerId: 1, clientY: 120 });
    fireEvent.pointerMove(window, { pointerId: 1, clientY: 175 });
    expect(firstRow.getAttribute('data-drag')).toBe('moving');
    expect(secondRow.getAttribute('data-drag')).toBe('after');
    fireEvent.pointerUp(window, { pointerId: 1, clientY: 175 });
    await waitFor(() => {
      expect(sent).toEqual([{ op: 'order', folder: FOLDER, projects: [LITHIUM, PROJECT] }]);
    });
    // Cancel leaves the order unchanged.
    sent = [];
    const rowsAfterDown = screen
      .getAllByRole('listitem')
      .filter((li) => li.hasAttribute('data-movable'));
    const [topAfter, bottomAfter] = rowsAfterDown;
    if (topAfter === undefined || bottomAfter === undefined) throw new Error('expected two rows');
    topAfter.getBoundingClientRect = () => box(100);
    bottomAfter.getBoundingClientRect = () => box(150);
    const gripBottom = bottomAfter.querySelector<HTMLElement>('[title="Drag to change the order"]');
    if (gripBottom === null) throw new Error('expected bottom grip');
    fireEvent.pointerDown(gripBottom, { button: 0, pointerId: 2, clientY: 175 });
    fireEvent.pointerMove(window, { pointerId: 2, clientY: 120 });
    fireEvent.pointerCancel(window, { pointerId: 2, clientY: 120 });
    expect(sent).toEqual([]);
    // Drag the second item back up onto the first.
    fireEvent.pointerDown(gripBottom, { button: 0, pointerId: 3, clientY: 175 });
    fireEvent.pointerMove(window, { pointerId: 3, clientY: 120 });
    expect(topAfter.getAttribute('data-drag')).toBe('before');
    fireEvent.pointerUp(window, { pointerId: 3, clientY: 120 });
    await waitFor(() => {
      expect(sent).toEqual([{ op: 'order', folder: FOLDER, projects: [PROJECT, LITHIUM] }]);
    });
    sent = [];
    fireEvent.click(screen.getByRole('button', { name: /^More for \u2068?Lithium\u2069?$/ }));
    expect(screen.queryByRole('menuitem', { name: 'Move down' })).toBeNull();
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Move up' }));
    await waitFor(() => {
      expect(sent).toEqual([{ op: 'order', folder: FOLDER, projects: [LITHIUM, PROJECT] }]);
    });
    // Alt and an arrow (View and a direction on a gamepad) move the focused row too.
    sent = [];
    const open = screen.getByRole('button', { name: 'Lithium' });
    expect(open.closest('[data-pad-move]')).not.toBeNull();
    // First already: up does nothing.
    fireEvent.keyDown(open, { key: 'ArrowUp', altKey: true });
    expect(sent).toEqual([]);
    fireEvent.keyDown(open, { key: 'ArrowDown', altKey: true });
    await waitFor(() => {
      expect(sent).toEqual([{ op: 'order', folder: FOLDER, projects: [PROJECT, LITHIUM] }]);
    });
    // Filtered, the order cannot change.
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'lith' } });
    expect(
      screen.getAllByRole('listitem').filter((li) => li.hasAttribute('data-movable')),
    ).toHaveLength(0);
  });

  it('makes a folder from a Modrinth collection and requests what the catalog lacks', async () => {
    let sent: unknown[] = [];
    const calls = setup(
      {
        mods_favs: () => ({ ...favs([]), folders: [] }),
        mods_fav_collection: () => ({
          name: 'Speed pack',
          projects: [PROJECT],
          missing: [
            { id: 'LIthium1', title: 'Lithium', link: 'https://modrinth.com/project/LIthium1' },
          ],
        }),
        mods_import: (args) => ({
          id: '00000000-0000-4000-8000-0000000000a1',
          input: args.input,
          state: 'queued',
          error: null,
          projectId: null,
          candidates: [],
          created: 1,
          finished: null,
        }),
        mods_favs_change: (args) => {
          sent = args.ops as unknown[];
          return favs([PROJECT]);
        },
      },
      'favourites',
    );
    fireEvent.click(await screen.findByRole('button', { name: 'From a Modrinth collection' }));
    const dialog = await screen.findByRole('dialog', { name: 'Folder from a Modrinth collection' });
    fireEvent.change(within(dialog).getByLabelText('Collection link'), {
      target: { value: 'https://modrinth.com/collection/AbCd1234' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Find' }));
    expect(await within(dialog).findByText('1 of 2 found in the catalog')).toBeVisible();
    expect(named('mods_fav_collection', calls)[0]?.args).toEqual({
      link: 'https://modrinth.com/collection/AbCd1234',
    });
    expect(within(dialog).getByLabelText('Name')).toHaveValue('Speed pack');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Request it' }));
    expect(await within(dialog).findByText('Requested')).toBeVisible();
    expect(named('mods_import', calls)[0]?.args).toEqual({
      input: 'https://modrinth.com/project/LIthium1',
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Create folder · 1' }));
    await waitFor(() => {
      expect(sent).toEqual([
        { op: 'folder', id: expect.any(String) as string, name: 'Speed pack', about: '' },
        { op: 'add', folder: expect.any(String) as string, project: PROJECT },
      ]);
    });
  });
});

describe('Installed content search, filters and bulk actions', () => {
  const richContent: ContentView = {
    items: [
      {
        path: 'mods/sodium.jar',
        folder: 'mods',
        name: 'sodium.jar',
        world: null,
        enabled: true,
        size: 1024,
        directory: false,
        projectId: PROJECT,
        versionId: VERSION,
        title: 'Sodium',
        versionNumber: '0.6.0',
        icon: null,
        dependency: false,
        source: 'modrinth',
        fromPack: false,
        pinned: false,
      },
      {
        path: 'mods/iris.jar',
        folder: 'mods',
        name: 'iris.jar',
        world: null,
        enabled: true,
        size: 4096,
        directory: false,
        projectId: '00000000-0000-4000-8000-000000000009',
        versionId: '00000000-0000-4000-8000-000000000019',
        title: 'Iris Shaders',
        versionNumber: '1.8.0',
        icon: null,
        dependency: false,
        source: 'modrinth',
        fromPack: false,
        pinned: false,
      },
      {
        path: 'mods/mine.jar.disabled',
        folder: 'mods',
        name: 'mine.jar',
        world: null,
        enabled: false,
        size: 2048,
        directory: false,
        projectId: null,
        versionId: null,
        title: null,
        versionNumber: null,
        icon: null,
        dependency: false,
        source: null,
        fromPack: false,
        pinned: false,
      },
      {
        path: 'saves/Ёжик/datapacks/terralith.zip',
        folder: 'datapacks',
        name: 'terralith.zip',
        world: 'Ёжик',
        enabled: true,
        size: 8192,
        directory: false,
        projectId: null,
        versionId: null,
        title: 'Terralith',
        versionNumber: '2.5',
        icon: null,
        dependency: false,
        source: null,
        fromPack: false,
        pinned: false,
      },
    ],
    worlds: ['Ёжик'],
    pack: null,
  };

  it('searches with U+0451 folded to U+0435, filters by status and folder, sorts, and hides Pin on datapacks', async () => {
    setup({ mods_content: () => richContent }, 'installed');
    const mods = await screen.findByRole('region', { name: /^Mods \d/ });
    const datapacks = await screen.findByRole('region', { name: /^Data packs \d/ });

    // Datapacks cannot be pinned by the core, so the Pin button is hidden on datapack rows.
    expect(within(mods).getAllByRole('button', { name: 'Pin version' })).toHaveLength(3);
    expect(within(datapacks).queryByRole('button', { name: 'Pin version' })).toBeNull();
    // Normal browse mode shows no selection checkboxes.
    expect(screen.queryByRole('checkbox', { name: /^Select / })).toBeNull();

    // Search folds U+0451 to U+0435 and matches world names too.
    const search = screen.getByRole('searchbox', { name: 'Search installed files' });
    fireEvent.change(search, { target: { value: 'ежик' } });
    expect(screen.getByText('Showing 1 of 4')).toBeVisible();
    expect(screen.getByText('Terralith')).toBeVisible();
    expect(screen.queryByText('Sodium')).toBeNull();

    // Clear search button restores all rows.
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    expect(screen.getByText('Sodium')).toBeVisible();

    // Filter by status (Disabled).
    const filterSelect = screen.getByRole('combobox', { name: 'Filter' });
    fireEvent.change(filterSelect, { target: { value: 'disabled' } });
    expect(screen.getByText('Showing 1 of 4')).toBeVisible();
    expect(screen.getByText('mine.jar')).toBeVisible();
    expect(screen.queryByText('Sodium')).toBeNull();

    // Filter combined with unmatched query shows empty-filter state + Reset filters.
    fireEvent.change(search, { target: { value: 'nonexistent-mod-xyz' } });
    expect(screen.getByText('Nothing matches these filters.')).toBeVisible();
    fireEvent.click(screen.getAllByRole('button', { name: 'Reset filters' })[0] as HTMLElement);
    expect(screen.getByText('Sodium')).toBeVisible();

    // Sort by size puts Iris Shaders (4096) before mine.jar (2048) before Sodium (1024) in Mods.
    const sortSelect = screen.getByRole('combobox', { name: 'Sort' });
    fireEvent.change(sortSelect, { target: { value: 'size' } });
    const modsAfterSort = screen.getByRole('region', { name: /^Mods \d/ });
    const titles = within(modsAfterSort)
      .getAllByRole('listitem')
      .map((li) => li.textContent);
    expect(titles[0]).toContain('Iris Shaders');
    expect(titles[1]).toContain('mine.jar');
    expect(titles[2]).toContain('Sodium');
  });

  it('supports Select mode, Shift-range selection, bulk toggle/pin/favs/remove with dependency checks', async () => {
    const calls = setup(
      {
        mods_content: () => richContent,
        mods_needed_by_many: (args) => {
          const paths = args.paths as string[];
          if (paths.includes('mods/sodium.jar') && !paths.includes('mods/iris.jar')) {
            return { neededBy: ['Iris Shaders'], unused: [] };
          }
          return {
            neededBy: [],
            unused: [{ path: 'mods/fabric-api.jar', title: 'Fabric API' }],
          };
        },
        mods_favs: () => ({ folders: [], notes: {}, shared: [], follows: [] }),
      },
      'installed',
    );
    await screen.findByRole('region', { name: /^Mods \d/ });

    // Enter explicit Select mode: per-row switches disappear, rows become selectable.
    fireEvent.click(screen.getByRole('button', { name: 'Select' }));
    expect(screen.queryByRole('switch')).toBeNull();

    // Shift+click range selection across Sodium (0) -> mine.jar (2) picks all 3 mods.
    const modsRegion = screen.getByRole('region', { name: /^Mods \d/ });
    const modChecks = within(modsRegion).getAllByRole('checkbox');
    fireEvent.click(modChecks[0] as HTMLElement);
    fireEvent.click(modChecks[2] as HTMLElement, { shiftKey: true });
    const bulkBar = screen.getByRole('region', { name: 'Bulk actions' });
    expect(within(bulkBar).getByText('Selected: 3')).toBeVisible();

    const reqPayload = (call: { args: Record<string, unknown> } | undefined) =>
      (call?.args.request as { payload: unknown } | undefined)?.payload;

    // Bulk enable sends only the disabled path.
    fireEvent.click(within(bulkBar).getByRole('button', { name: 'Turn on' }));
    await waitFor(() => {
      expect(named('mods_set_enabled_many', calls)).toHaveLength(1);
    });
    expect(reqPayload(named('mods_set_enabled_many', calls)[0])).toEqual({
      instanceId: fabric.id,
      paths: ['mods/mine.jar.disabled'],
      enabled: true,
    });
    // Selection clears after successful action.
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Bulk actions' })).toBeNull();
    });

    // Select only Sodium and try bulk disable -> dependency warning opens inline Confirm.
    fireEvent.click(within(modsRegion).getByRole('checkbox', { name: 'Select ⁨Sodium⁩' }));
    const bar2 = screen.getByRole('region', { name: 'Bulk actions' });
    fireEvent.click(within(bar2).getByRole('button', { name: 'Turn off' }));
    expect(
      await within(bar2).findByText(
        /These enabled mods need some of the selected files: ⁨Iris Shaders⁩/,
      ),
    ).toBeVisible();
    fireEvent.click(within(bar2).getByRole('button', { name: 'Turn off anyway' }));
    await waitFor(() => {
      expect(named('mods_set_enabled_many', calls)).toHaveLength(2);
    });
    expect(reqPayload(named('mods_set_enabled_many', calls)[1])).toEqual({
      instanceId: fabric.id,
      paths: ['mods/sodium.jar'],
      enabled: false,
    });
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Bulk actions' })).toBeNull();
    });

    // Use Select all (3) in panel header -> bulk pin via More menu.
    fireEvent.click(within(modsRegion).getByRole('button', { name: 'Select all (3)' }));
    const bar3 = screen.getByRole('region', { name: 'Bulk actions' });
    fireEvent.click(within(bar3).getByRole('button', { name: 'More bulk actions' }));
    fireEvent.click(
      within(screen.getByRole('menu')).getByRole('menuitem', { name: 'Pin selected' }),
    );
    await waitFor(() => {
      expect(named('mods_pin_many', calls)).toHaveLength(1);
    });
    expect(reqPayload(named('mods_pin_many', calls)[0])).toEqual({
      instanceId: fabric.id,
      paths: ['mods/sodium.jar', 'mods/iris.jar', 'mods/mine.jar.disabled'],
      pinned: true,
    });
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Bulk actions' })).toBeNull();
    });

    // Select Sodium + Iris -> open Save selected to a folder, then bulk Remove with unused library checkbox.
    fireEvent.click(within(modsRegion).getByRole('checkbox', { name: 'Select ⁨Sodium⁩' }));
    fireEvent.click(within(modsRegion).getByRole('checkbox', { name: 'Select ⁨Iris Shaders⁩' }));
    const bar4 = screen.getByRole('region', { name: 'Bulk actions' });
    fireEvent.click(within(bar4).getByRole('button', { name: 'More bulk actions' }));
    fireEvent.click(
      within(screen.getByRole('menu')).getByRole('menuitem', {
        name: 'Save selected to a folder',
      }),
    );
    const saveDialog = await screen.findByRole('dialog');
    expect(within(saveDialog).getByText(/2 projects from the catalog/)).toBeVisible();
    fireEvent.click(within(saveDialog).getByRole('button', { name: 'Cancel' }));

    fireEvent.click(within(bar4).getByRole('button', { name: 'Remove' }));
    expect(
      await within(bar4).findByText(/Remove 2 selected files from the installation/),
    ).toBeVisible();
    expect(
      within(bar4).getByRole('checkbox', {
        name: /Also remove libraries only these mods needed: ⁨Fabric API⁩/,
      }),
    ).toBeChecked();
    fireEvent.click(within(bar4).getByRole('button', { name: 'Remove (2)' }));
    await waitFor(() => {
      expect(named('mods_remove_many', calls)).toHaveLength(1);
    });
    expect(reqPayload(named('mods_remove_many', calls)[0])).toEqual({
      instanceId: fabric.id,
      paths: ['mods/sodium.jar', 'mods/iris.jar', 'mods/fabric-api.jar'],
      withoutCopy: false,
    });

    // Exit Select mode via Done button.
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(screen.getAllByRole('switch').length).toBeGreaterThan(0);
  });
});
