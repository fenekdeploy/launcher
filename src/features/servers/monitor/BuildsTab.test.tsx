import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { AppSnapshot, MyBuild, MyServer } from '../../../lib/contracts';
import { accountFixture, snapshotFixture } from '../../../test/fixtures';
import { MyServers } from './MyServers';
import { serverQrSvg } from './qrPicture';
import { forgetMonitor } from './useMonitor';

type Calls = { cmd: string; args: Record<string, unknown> }[];
type Answer = (args: Record<string, unknown>) => unknown;

const VERSION = '0f8fad5b-d9cb-469f-a165-70867728950e';
const SHARED = '7c9e6679-7425-40de-944b-e07fc1f90ae7';

/** A string the core answers with, where a bare string is a problem's word. */
class Text {
  constructor(readonly text: string) {}
}

/** The core: each command answers with what `answers` gives, a string rejects. */
function backend(answers: Record<string, Answer>): Calls {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (cmd === 'list_supported_versions') {
      return {
        versions: ['1.21.11', '1.21.4', '1.20.1'].map((id) => ({
          id,
          versionType: 'release',
          special: null,
        })),
      };
    }
    const answer = answers[cmd];
    if (answer === undefined) return null;
    const found = answer(given);
    if (found instanceof Text) return found.text;
    // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with the problem's word
    if (typeof found === 'string') throw found;
    return found;
  });
  return calls;
}

const sent = (calls: Calls, cmd: string) => calls.filter((call) => call.cmd === cmd);

function signedIn(): AppSnapshot {
  return snapshotFixture({
    account: accountFixture({
      launcherAccount: {
        id: 'acc-1',
        nick: 'Someone',
        emailVerified: true,
        signingIn: false,
        needsSignIn: false,
        problem: null,
        phoneOperationId: null,
      },
    }),
  });
}

function server(overrides: Partial<MyServer> = {}): MyServer {
  return {
    id: '7',
    address: 'play.example.net',
    name: 'Block Town',
    text: 'Survival.',
    oldest: '1.20.1',
    newest: '1.21.11',
    langs: ['en'],
    tags: ['survival'],
    modded: true,
    icon: null,
    banner: null,
    state: 'live',
    verified: true,
    created: 1_800_000_000,
    published: 1_800_000_100,
    role: 'owner',
    up: true,
    online: 4,
    max: 20,
    licensed: false,
    downSince: null,
    changes: [],
    history: [],
    people: [{ account: 'acc-1', role: 'owner', since: 1_800_000_000, me: true }],
    hours: [],
    inCatalog: true,
    votes: 0,
    uptime: 99,
    category: 'survival',
    place: 1,
    launcher: null,
    builds: [],
    join: { now: true, check: true, banned: [] },
    serverMods: null,
    alerts: { enabled: false, masked: null },
    listed: true,
    short: null,
    link: {
      keyAt: null,
      listAt: null,
      game: null,
      loader: null,
      loaderVersion: null,
      mods: 0,
      pack: null,
    },
    ...overrides,
  };
}

const full: MyBuild = {
  n: 1,
  name: 'Full',
  kind: 'pack',
  source: 'big-pack',
  version: null,
  game: '1.21.11',
  loader: 'neoforge',
  weak: false,
  main: true,
  waiting: false,
  picture: null,
  pictureWaiting: null,
};

const catalog: Record<string, Answer> = {
  mods_search: () => ({
    total: 1,
    hits: [{ id: 'p-big', slug: 'big-pack', title: 'Big Pack', icon: null }],
  }),
  mods_project: ({ project }) => ({
    id: project === 'big-pack' ? 'p-big' : 'p-other',
    title: project === 'big-pack' ? 'Big Pack' : 'Freecam',
    icon: null,
  }),
  mods_versions_page: () => ({
    total: 3,
    versions: [],
    games: ['1.21.11', '1.21.4', '24w14a'],
    loaders: ['neoforge', 'fabric', 'liteloader'],
  }),
  mods_versions: ({ game, loader }) =>
    game === '1.21.11' && loader === 'neoforge' ? [{ id: VERSION, number: '2.4.1' }] : [],
  mods_version: ({ version }) => ({
    id: version,
    number: version === SHARED ? '1.0' : '2.4.1',
    games: ['1.20.1'],
    loaders: ['fabric'],
  }),
  mods_shared: ({ code }) =>
    code === 'K7QM3XRP'
      ? { code: 'K7QM-3XRP', version: SHARED, project: 'p-light', title: 'Light', created: 1 }
      : 'not_found',
};

async function openBuilds(answers: Record<string, Answer>, mine: MyServer) {
  const calls = backend({
    ...catalog,
    monitor_mine: () => ({ servers: [mine], claims: [] }),
    ...answers,
  });
  render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
  const list = await screen.findByRole('list', { name: 'Your servers' });
  fireEvent.click(within(list).getByRole('button', { name: 'Block Town' }));
  fireEvent.click(screen.getByRole('tab', { name: 'Modpacks and joining' }));
  return calls;
}

afterEach(() => {
  cleanup();
  forgetMonitor();
});

describe('BuildsTab', () => {
  it('connects Fenek Link and builds from the server’s pack, never pinned', async () => {
    const noKey = server();
    const linked = server({
      link: {
        keyAt: 1_800_000_000,
        listAt: 1_800_000_100,
        game: '1.20.1',
        loader: 'fabric',
        loaderVersion: '0.16.0',
        mods: 3,
        pack: {
          code: 'K7QM3XRP',
          kept: 1,
          missing: [{ id: 'lesnoe_core', version: '2.3' }],
          serverOnly: [{ id: 'luckperms', version: '5' }],
          problem: null,
          at: 1_800_000_100,
        },
      },
    });
    let now = noKey;
    const calls = await openBuilds(
      {
        monitor_mine: () => ({ servers: [now], claims: [] }),
        monitor_link_key: () => {
          now = linked;
          return new Text('fl_' + 'A'.repeat(43));
        },
        monitor_builds_save: () => ({ waiting: ['build1'] }),
        monitor_link_mod_upload: () => ({
          outcome: 'shared',
          projectId: 'own1',
          versionId: 'v1',
          code: 'Q7MKX3RP',
          checking: true,
        }),
      },
      noKey,
    );
    fireEvent.click(screen.getByRole('button', { name: /^Add a modpack/ }));
    let dialog = screen.getByRole('dialog', { name: 'New modpack' });
    fireEvent.click(within(dialog).getByRole('radio', { name: 'From the server' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Connect Fenek Link' }));
    // A server without a key gets one at once, shown with its number for the config.
    const connect = await screen.findByRole('dialog', { name: 'Connect Fenek Link' });
    expect(await within(connect).findByText('key=fl_' + 'A'.repeat(43))).toBeTruthy();
    expect(within(connect).getByText('listing=7')).toBeTruthy();
    expect(sent(calls, 'monitor_link_key')).toEqual([
      { cmd: 'monitor_link_key', args: { id: '7' } },
    ]);
    fireEvent.click(within(connect).getByRole('button', { name: 'Done' }));

    dialog = await screen.findByRole('dialog', { name: 'New modpack' });
    expect(await within(dialog).findByText('Connected')).toBeTruthy();
    expect(within(dialog).getByText('Not in the catalog: lesnoe_core 2.3')).toBeTruthy();
    // The owner uploads the mod the catalog lacks, for the server's game and loader.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Upload 1 mod' }));
    expect(
      await within(dialog).findByText(
        'The mod is being checked. The pack picks it up once the check passes.',
      ),
    ).toBeTruthy();
    expect(sent(calls, 'monitor_link_mod_upload')[0]?.args).toMatchObject({
      game: '1.20.1',
      loader: 'fabric',
    });
    expect(within(dialog).queryByRole('radio', { name: 'Latest' })).toBeNull();
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: 'Season 4' } });
    const save = within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Save' });
    await waitFor(() => {
      expect(save.disabled).toBe(false);
    });
    fireEvent.click(save);
    await waitFor(() => {
      expect(sent(calls, 'monitor_builds_save')).toHaveLength(1);
    });
    const [saved] = sent(calls, 'monitor_builds_save');
    expect(JSON.stringify(saved?.args)).toContain(
      '"kind":"code","source":"K7QM3XRP","version":null',
    );
  });

  it('uploads a pack file and builds from the code it was shared by', async () => {
    const calls = await openBuilds(
      {
        mods_import_pick: () => ({
          found: [
            { key: 1, format: 'mrpack', name: 'lesnoe-season4', game: '1.20.1', loader: 'fabric' },
          ],
          skipped: 0,
          freeBytes: null,
        }),
        mods_enqueue_import: () => ({ instances: [{ id: 'up1' }], operations: [] }),
        get_app_snapshot: () => ({ instances: [{ id: 'up1', busy: false }], queue: [] }),
        mods_publish_check: () => ({
          check: {
            linked: 139,
            linkedPaths: [],
            own: ['mods/a.jar', 'mods/b.jar', 'mods/c.jar'],
            bundled: 48,
            bytes: 1,
            missing: [],
            refused: [],
            tooBig: [],
            published: null,
          },
          pack: null,
          code: null,
          who: null,
          nextForAll: '1',
          nextForCode: '1',
          name: 'lesnoe-season4',
        }),
        mods_publish: () => ({
          outcome: 'published',
          projectId: 'p',
          slug: 's',
          versionId: 'v',
          code: 'K7QM3XRP',
        }),
        monitor_builds_save: () => ({ waiting: ['build1'] }),
      },
      server(),
    );
    fireEvent.click(screen.getByRole('button', { name: /^Add a modpack/ }));
    const dialog = screen.getByRole('dialog', { name: 'New modpack' });
    fireEvent.click(within(dialog).getByRole('radio', { name: 'From the server' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Upload file' }));
    expect(await within(dialog).findByText('139 mods from the catalog')).toBeTruthy();
    expect(within(dialog).getByText('3 of your own mods will be checked first')).toBeTruthy();
    expect(within(dialog).getByText('48 settings files')).toBeTruthy();
    // It goes by link, never to everyone.
    const [published] = sent(calls, 'mods_publish');
    expect(JSON.stringify(published?.args)).toContain('"who":"link"');
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: 'Season 4' } });
    const save = within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Save' });
    await waitFor(() => {
      expect(save.disabled).toBe(false);
    });
    fireEvent.click(save);
    await waitFor(() => {
      expect(sent(calls, 'monitor_builds_save')).toHaveLength(1);
    });
    const [saved] = sent(calls, 'monitor_builds_save');
    expect(JSON.stringify(saved?.args)).toContain('"kind":"code","source":"K7QM3XRP"');
  });

  it('adds a build from the catalog with the pack’s own version and loader', async () => {
    const calls = await openBuilds(
      { monitor_builds_save: () => ({ waiting: ['build1'] }) },
      server(),
    );
    expect(screen.getByText('No modpacks yet. Players join with their own mods.')).toBeTruthy();
    expect(screen.queryByText('How players join')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^Add a modpack/ }));
    const dialog = screen.getByRole('dialog', { name: 'New modpack' });
    const save = within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Save' });
    expect(save.disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole('searchbox', { name: 'Find a modpack…' }), {
      target: { value: 'big' },
    });
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Big Pack' }));
    expect(within(dialog).getByLabelText('Name')).toHaveProperty('value', 'Big Pack');
    // Only releases and our loaders are offered; the newest come first.
    const game = await within(dialog).findByLabelText<HTMLSelectElement>('Minecraft version');
    expect([...game.options].map((o) => o.value)).toEqual(['1.21.11', '1.21.4']);
    const loader = within(dialog).getByLabelText<HTMLSelectElement>('Loader');
    expect([...loader.options].map((o) => o.textContent)).toEqual(['NeoForge', 'Fabric']);
    await waitFor(() => {
      expect(save.disabled).toBe(false);
    });
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Keep 2.4.1' }));
    fireEvent.click(save);
    expect(
      await screen.findByText('Saved. A moderator will review it, usually within a day.'),
    ).toBeTruthy();
    expect(sent(calls, 'monitor_builds_save')[0]?.args).toEqual({
      id: '7',
      builds: [
        {
          n: 1,
          name: 'Big Pack',
          kind: 'pack',
          source: 'big-pack',
          version: VERSION,
          game: '1.21.11',
          loader: 'neoforge',
          weak: false,
          main: true,
        },
      ],
      join: { now: true, check: true, banned: [] },
    });
  });

  it('holds a second build to the first one’s game version and loader', async () => {
    const calls = await openBuilds({}, server({ builds: [full] }));
    expect(screen.getByText('All use the same version: Minecraft 1.21.11 · NeoForge')).toBeTruthy();
    expect(await screen.findByText(/Catalog · Big Pack/)).toBeTruthy();
    // The ways in to put where the players are, with the main build.
    expect(screen.getByText('fenek://play/7')).toBeTruthy();
    expect(screen.getByText('https://fenek.to/play/7/')).toBeTruthy();
    expect(screen.getByText('--play 7 --build 1')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Copy: Launch options' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: /^Add a modpack/ }));
    const dialog = screen.getByRole('dialog', { name: 'New modpack' });
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Modpack code' }));
    const code = within(dialog).getByLabelText('Modpack code');
    fireEvent.change(code, { target: { value: 'nope' } });
    expect(sent(calls, 'mods_shared')).toHaveLength(0);
    fireEvent.change(code, { target: { value: 'k7qm-3xrp' } });
    expect(await within(dialog).findByText('Light')).toBeTruthy();
    expect(
      await within(dialog).findByText(
        'This modpack has no version for Minecraft 1.21.11 · NeoForge, which your other modpacks use.',
      ),
    ).toBeTruthy();
    fireEvent.change(within(dialog).getByLabelText('Name'), { target: { value: 'Light' } });
    expect(within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Save' }).disabled).toBe(
      true,
    );
    expect(within(dialog).queryByLabelText('Minecraft version')).toBeNull();
    expect(sent(calls, 'mods_shared')[0]?.args).toEqual({ code: 'K7QM3XRP' });
  });

  it('gives the page by its short name and its QR code with our logo', async () => {
    await openBuilds({}, server({ builds: [full], short: 'blocktown' }));
    expect(screen.getByText('https://fenek.to/play/blocktown/')).toBeTruthy();
    // The launcher's own link keeps the number.
    expect(screen.getByText('fenek://play/7')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'QR code' }));
    const dialog = screen.getByRole('dialog', { name: "The server's QR code" });
    const picture = within(dialog).getByRole<HTMLImageElement>('img');
    const svg = decodeURIComponent(picture.src.slice(picture.src.indexOf(',') + 1));
    expect(svg.startsWith('<svg')).toBe(true);
    expect(svg).toContain('<svg x="'); // the nested logo
    expect(within(dialog).getByText('fenek.to/play/blocktown/')).toBeTruthy();
    expect(within(dialog).getByRole('button', { name: 'Save the picture' })).toBeTruthy();
  });

  it('makes a level H code of the link that carries the logo', () => {
    const svg = serverQrSvg('https://fenek.to/play/blocktown/?from=qr', 256, 'A <b>"code"</b>');
    expect(svg).not.toBeNull();
    expect(svg).toContain('aria-label="A &#60;b&#62;&#34;code&#34;&#60;/b&#62;"');
    expect(svg).not.toContain('<script');
  });

  it('shows the server mods each Forge or NeoForge build lacks', async () => {
    const light: MyBuild = { ...full, n: 2, name: 'Light', main: false };
    const many = Array.from({ length: 15 }, (_, i) => ({ id: `extra${String(i)}`, version: '1' }));
    const calls = await openBuilds(
      {
        monitor_build_facts: () => [
          { n: 1, version: VERSION, mods: 3, bytes: 1, modIds: ['create', 'jei', 'spark'] },
          { n: 2, version: VERSION, mods: 1, bytes: 1, modIds: null },
        ],
      },
      server({
        builds: [full, light],
        serverMods: {
          at: 1_800_000_000,
          mods: [
            { id: 'minecraft', version: '1.21.11' },
            { id: 'neoforge', version: '21.11.1' },
            { id: 'create', version: '6.0' },
            { id: 'jei', version: '19' },
            { id: 'luckperms', version: '' },
            { id: 'ftbchunks', version: '2101.1' },
            ...many,
          ],
          truncated: true,
        },
      }),
    );
    expect(await screen.findByText('missing 16 server mods')).toBeTruthy();
    // The loader, a mod the server needs alone and what the build has are not missed.
    expect(screen.getByText('ftbchunks')).toBeTruthy();
    expect(screen.queryByText('minecraft')).toBeNull();
    expect(screen.queryByText('luckperms')).toBeNull();
    expect(screen.queryByText('create')).toBeNull();
    expect(screen.getByText('and 4 more')).toBeTruthy();
    expect(screen.getByText('the catalog is still checking the modpack')).toBeTruthy();
    expect(screen.getByText('The server didn’t list all its mods.')).toBeTruthy();
    expect(sent(calls, 'monitor_build_facts')[0]?.args).toEqual({ id: '7' });
  });

  it('says when the server was not asked yet or lists no mods', async () => {
    const calls = await openBuilds({}, server({ builds: [full] }));
    expect(await screen.findByText('We’ll compare the server’s mods within a day.')).toBeTruthy();
    expect(sent(calls, 'monitor_build_facts')).toHaveLength(0);
    cleanup();
    forgetMonitor();
    await openBuilds(
      {},
      server({ builds: [full], serverMods: { at: 1, mods: null, truncated: false } }),
    );
    expect(
      await screen.findByText('The server doesn’t list its mods, so there’s nothing to compare.'),
    ).toBeTruthy();
    cleanup();
    forgetMonitor();
    // Fabric builds and a switched-off check show nothing.
    await openBuilds(
      {},
      server({
        builds: [{ ...full, loader: 'fabric' }],
        join: { now: true, check: false, banned: [] },
      }),
    );
    expect(screen.queryByText(/compare the server’s mods within a day/)).toBeNull();
  });

  it('changes the rules at once and removes a build after the question', async () => {
    const calls = await openBuilds(
      { monitor_builds_save: () => ({ waiting: [] }) },
      server({ builds: [full], join: { now: true, check: true, banned: ['freecam'] } }),
    );
    expect(await screen.findByText('Freecam')).toBeTruthy();
    fireEvent.click(screen.getByRole('switch', { name: /Check mods when joining/ }));
    await screen.findByText('Saved.');
    fireEvent.click(screen.getByRole('button', { name: 'Remove Freecam' }));
    await waitFor(() => {
      expect(sent(calls, 'monitor_builds_save')).toHaveLength(2);
    });
    const saves = sent(calls, 'monitor_builds_save').map((c) => c.args.join);
    expect(saves).toEqual([
      { now: true, check: false, banned: ['freecam'] },
      { now: true, check: true, banned: [] },
    ]);

    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    const dialog = screen.getByRole('dialog', { name: 'Modpack “Full”' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove the modpack' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }));
    await waitFor(() => {
      expect(sent(calls, 'monitor_builds_save')).toHaveLength(3);
    });
    expect(sent(calls, 'monitor_builds_save')[2]?.args.builds).toEqual([]);
  });

  it('names a refusal and has no tab for a server not proved', async () => {
    await openBuilds({ monitor_builds_save: () => 'banned' }, server());
    fireEvent.click(screen.getByRole('switch', { name: /Join the server right after/ }));
    expect(await screen.findByText('You can ban up to 50 mods from the catalog.')).toBeTruthy();
    cleanup();
    forgetMonitor();
    backend({ monitor_mine: () => ({ servers: [server({ verified: false })], claims: [] }) });
    render(<MyServers snapshot={signedIn()} onBack={() => {}} onAdd={() => {}} />);
    const list = await screen.findByRole('list', { name: 'Your servers' });
    fireEvent.click(within(list).getByRole('button', { name: 'Block Town' }));
    expect(screen.queryByRole('tab', { name: 'Modpacks and joining' })).toBeNull();
  });
});
