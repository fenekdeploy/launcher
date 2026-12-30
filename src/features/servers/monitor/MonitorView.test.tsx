import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  MonitorDetails,
  MonitorPage,
  MonitorQuery,
  MonitorServer,
  ServerAd,
} from '../../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../../test/fixtures';
import { forgetServerAds } from '../../feed/useServerAds';
import { onOpenReview, type ReviewPrefill } from '../../reviews/openReview';
import { FIRST_QUERY, pageNumbers, sparkline } from './monitor';
import { MonitorView } from './MonitorView';
import { forgetMonitor } from './useMonitor';
import { forgetTrusted, trust } from '../trusted';

function server(id: string, overrides: Partial<MonitorServer> = {}): MonitorServer {
  return {
    id,
    name: `Server ${id}`,
    address: `play${id}.example.net`,
    oldest: '1.20.1',
    newest: '1.21.11',
    langs: ['en'],
    tags: ['survival'],
    modded: false,
    verified: false,
    icon: null,
    banner: null,
    up: true,
    online: 100 - Number(id),
    max: 500,
    licensed: false,
    votes: Number(id) * 3,
    uptime: 99,
    added: 1_800_000_000,
    buildCount: 0,
    ...overrides,
  };
}

function ad(id: string): ServerAd {
  return {
    id,
    name: `Ad ${id}`,
    address: `ad${id}.example.net`,
    text: 'An ad.',
    version: '1.21.4',
    versions: ['1.21.4'],
    icon: null,
    up: true,
    online: 5,
    max: 50,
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

type Calls = { cmd: string; args: Record<string, unknown> }[];

interface Backend {
  pages: (query: MonitorQuery) => MonitorPage | string;
  details?: (id: string) => MonitorDetails | string;
  /** Any other command; undefined falls through. */
  other?: (cmd: string, args: Record<string, unknown>) => unknown;
}

function backend({ pages, details, other }: Backend): Calls {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (cmd === 'monitor_page') {
      const found = pages(given.query as MonitorQuery);
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with the problem's word
      if (typeof found === 'string') throw found;
      return found;
    }
    if (cmd === 'monitor_categories') {
      return [
        { key: 'all', count: 1248 },
        { key: 'pvp', count: 120 },
      ];
    }
    if (cmd === 'monitor_server') {
      const found = details?.(given.id as string) ?? 'not_found';
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core rejects with the problem's word
      if (typeof found === 'string') throw found;
      return found;
    }
    const answered = other?.(cmd, given);
    if (answered !== undefined) return answered;
    if (cmd === 'list_supported_versions') {
      return {
        versions: [
          { id: '1.21.11', versionType: 'release', special: null },
          { id: '25w14a', versionType: 'snapshot', special: null },
          { id: '1.20.1', versionType: 'release', special: null },
        ],
      };
    }
    return null;
  });
  return calls;
}

const onePage = (servers: MonitorServer[], extra: Partial<MonitorPage> = {}): MonitorPage => ({
  servers,
  ads: [],
  total: servers.length,
  page: 1,
  pages: 1,
  moved: 0,
  ...extra,
});

const queries = (calls: Calls) =>
  calls.filter((c) => c.cmd === 'monitor_page').map((c) => c.args.query as MonitorQuery);

/** The lines of the table, not the tags inside them. */
function items(): HTMLElement[] {
  return within(screen.getByRole('list', { name: 'Servers in the catalog' }))
    .getAllByRole('listitem')
    .filter((item) => item.parentElement?.getAttribute('aria-label') === 'Servers in the catalog');
}

function names(): string[] {
  return items().map((item) => item.querySelector('bdi')?.textContent ?? '');
}

afterEach(() => {
  cleanup();
  forgetMonitor();
  forgetServerAds();
  forgetTrusted();
  window.localStorage.clear();
  vi.useRealTimers();
});

describe('MonitorView', () => {
  it('lists a page of servers under the fitting ads, as text', async () => {
    const calls = backend({
      pages: () =>
        onePage(
          [server('1', { name: '<b>One</b>', verified: true, licensed: true }), server('2')],
          {
            ads: [ad('9')],
            total: 2,
          },
        ),
    });
    const onBack = vi.fn();
    render(<MonitorView snapshot={snapshotFixture()} onBack={onBack} />);
    expect(await screen.findByRole('button', { name: 'More about <b>One</b>' })).toBeVisible();
    expect(document.querySelector('b')).toBeNull();
    expect(names()).toEqual(['Ad 9', '<b>One</b>', 'Server 2']);
    expect(queries(calls)[0]).toEqual(FIRST_QUERY);
    // The ad is marked, the catalog's servers are numbered.
    const [first, second] = items();
    if (first === undefined || second === undefined) throw new Error('no lines');
    expect(first).toHaveTextContent('Ad');
    expect(second).toHaveTextContent(/^1/);
    expect(within(second).getByText('Address verified by the owner')).toBeInTheDocument();
    expect(within(second).getByText('Licence needed')).toBeInTheDocument();
    // The menu has its counts, the title the catalog's size.
    expect(screen.getByRole('button', { name: /PvP\s*120/ })).toBeVisible();
    expect(screen.getByText('1,248 servers')).toBeVisible();
    expect(screen.getByText('1–2 of 2')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Servers' }));
    expect(onBack).toHaveBeenCalled();
  });

  it('shows a picture and the adding, not an empty table, when the catalog is empty', async () => {
    backend({ pages: () => onePage([]) });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    expect(
      await screen.findByRole('heading', { name: 'No servers in the catalog yet' }),
    ).toBeVisible();
    expect(screen.queryByRole('textbox', { name: 'Server name or address' })).toBeNull();
    // The adding is offered once, in the card, not again at the top.
    expect(screen.getAllByRole('button', { name: /Add a server for free/ })).toHaveLength(1);
  });

  it('counts the servers moved up among the ads', async () => {
    backend({
      pages: () => onePage([server('1')], { ads: [ad('9')], total: 2, moved: 1 }),
    });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    await screen.findByText('1–2 of 2');
    expect(screen.queryByRole('navigation', { name: /page/i })).toBeNull();
  });

  it('asks again for each category, filter and page, from page 1', async () => {
    const calls = backend({
      pages: (query) =>
        onePage([server(String(query.page))], { total: 95, page: query.page, pages: 4 }),
    });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    await screen.findByText('1–1 of 95');
    fireEvent.click(screen.getByRole('button', { name: 'Page 4' }));
    await screen.findByText('91–91 of 95');
    expect(queries(calls).at(-1)?.page).toBe(4);
    expect(screen.getByRole('button', { name: 'Page 4' })).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('button', { name: 'Next page' })).toBeDisabled();

    fireEvent.click(screen.getByRole('button', { name: /PvP/ }));
    await waitFor(() => {
      expect(queries(calls).at(-1)).toMatchObject({ category: 'pvp', page: 1 });
    });
    expect(screen.getByRole('button', { name: /PvP/ })).toHaveAttribute('aria-current', 'true');
    fireEvent.change(screen.getByRole('combobox', { name: 'Version' }), {
      target: { value: '1.21.11' },
    });
    fireEvent.change(screen.getByRole('combobox', { name: 'Language' }), {
      target: { value: 'ru' },
    });
    fireEvent.change(screen.getByRole('combobox', { name: 'Language' }), {
      target: { value: '<script>' },
    });
    fireEvent.click(screen.getByRole('radio', { name: 'Needed' }));
    fireEvent.click(screen.getByRole('switch', { name: 'Online only' }));
    fireEvent.click(screen.getByRole('switch', { name: 'Verified only' }));
    // The list keeps one order: no sort control.
    expect(screen.queryByRole('combobox', { name: 'Sort' })).toBeNull();
    await waitFor(() => {
      expect(queries(calls).at(-1)).toEqual({
        ...FIRST_QUERY,
        category: 'pvp',
        version: '1.21.11',
        lang: '',
        licensed: true,
        online: true,
        verified: true,
      });
    });
    // Only releases are offered.
    const versions = within(screen.getByRole('combobox', { name: 'Version' }))
      .getAllByRole('option')
      .map((option) => option.textContent);
    expect(versions).toEqual(['Any', '1.21.11', '1.20.1']);
  });

  it('searches once typing stops, trimmed and bounded', async () => {
    const calls = backend({ pages: () => onePage([server('1')]) });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    await screen.findByText('1–1 of 1');
    vi.useFakeTimers();
    const box = screen.getByRole('searchbox', { name: 'Server name or address' });
    fireEvent.change(box, { target: { value: '  block ' } });
    fireEvent.change(box, { target: { value: '  block   town ' } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    vi.useRealTimers();
    await waitFor(() => {
      expect(queries(calls).filter((q) => q.search !== '')).toEqual([
        { ...FIRST_QUERY, search: 'block town' },
      ]);
    });
    fireEvent.change(box, { target: { value: 'x'.repeat(100) } });
    expect((box as HTMLInputElement).value).toHaveLength(64);
  });

  it('opens a server in full and plays it without counting an ad', async () => {
    const ready = instanceFixture({ id: 'ready-1', versionId: '1.20.1', health: 'ready' });
    const calls = backend({
      pages: () => onePage([server('1')]),
      details: (id) => ({
        server: server(id),
        text: 'Survival.\nEvents on weekends.',
        hours: [
          { at: 1, up: true, online: 10 },
          { at: 2, up: false, online: null },
          { at: 3, up: true, online: 30 },
        ],
        versions: ['1.21.11', '1.21.4', '1.20.1'],
        category: 'survival',
        place: 3,
        builds: [],
        join: { now: false, check: false, banned: [] },
      }),
    });
    render(
      <MonitorView snapshot={snapshotFixture({ instances: [ready] })} onBack={() => undefined} />,
    );
    const toggle = await screen.findByRole('button', { name: 'More about Server 1' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(await screen.findByText(/Events on weekends/)).toBeVisible();
    expect(calls.find((c) => c.cmd === 'monitor_server')?.args).toEqual({ id: '1' });
    expect(screen.getByText('#3 in Survival')).toBeVisible();
    expect(
      screen.getByRole('img', { name: 'Players in the last 24 hours: 10 to 30' }),
    ).toBeVisible();
    expect(screen.getByText(/99% uptime over 7 days/)).toBeVisible();

    const panel = document.getElementById(toggle.getAttribute('aria-controls') ?? '');
    if (panel === null) throw new Error('no panel');
    // The server's own version carries a star, not words.
    const offered = within(within(panel).getByRole('combobox', { name: 'Version to play' }))
      .getAllByRole('option')
      .map((option) => option.textContent);
    expect(offered.filter((text) => text.endsWith(' ★'))).toHaveLength(1);
    expect(offered.join('|')).not.toMatch(/the server's/);
    fireEvent.change(within(panel).getByRole('combobox', { name: 'Version to play' }), {
      target: { value: '1.20.1' },
    });
    fireEvent.click(within(panel).getByRole('button', { name: /^Play on Server 1, 1\.20\.1/ }));
    await waitFor(() => {
      const launch = calls.find((c) => c.cmd === 'launch_game');
      expect(launch?.args.request).toMatchObject({
        payload: {
          instanceId: 'ready-1',
          server: 'play1.example.net',
          catalog: true,
          catalogServer: '1',
        },
      });
    });
    const launch = calls.find((c) => c.cmd === 'launch_game');
    expect(
      (launch?.args.request as { payload: Record<string, unknown> }).payload.ad,
    ).toBeUndefined();
    expect(calls.some((c) => c.cmd === 'feed_server_ad_event')).toBe(false);
    // The pick is remembered for this server.
    expect(window.localStorage.getItem('monitor.version.1')).toBe('1.20.1');
  });

  it('plays a server with the build the player agreed to, in its own installation', async () => {
    const version = (n: number) => `0000000${String(n)}-0000-4000-8000-000000000000`;
    const build = (n: number, name: string, main: boolean) => ({
      n,
      name,
      kind: 'pack' as const,
      source: `pack-${String(n)}`,
      version: null,
      game: '1.21.1',
      loader: 'fabric' as const,
      weak: false,
      main,
      picture: null,
    });
    const calls = backend({
      pages: () => onePage([server('1', { verified: true, modded: true, buildCount: 2 })]),
      details: (id) => ({
        server: server(id, { verified: true, modded: true }),
        text: 'Survival with mods.',
        hours: [],
        versions: ['1.21.1'],
        category: 'survival',
        place: 3,
        builds: [build(1, 'Full', true), build(2, 'Lite', false)],
        join: { now: true, check: false, banned: [] },
      }),
      other: (cmd, args) => {
        if (cmd === 'monitor_build_facts') {
          return [
            { n: 1, version: version(1), mods: 146, bytes: 1400 * 1024 * 1024 },
            { n: 2, version: version(2), mods: 61, bytes: 420 * 1024 * 1024 },
          ];
        }
        if (cmd === 'monitor_build_instance') {
          // Nothing is installed before the player's word.
          if (args.accept === null) {
            return {
              instanceId: null,
              ready: false,
              preparing: false,
              consent: {
                version: version(Number(args.n)),
                first: true,
                mods: 146,
                bytes: 1,
                game: '1.21.1',
                loader: 'fabric',
                newGame: false,
                moreMods: 0,
                moreBytes: 0,
              },
            };
          }
          return { instanceId: 'build-2', ready: true, consent: null, preparing: false };
        }
        return undefined;
      },
    });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    const toggle = await screen.findByRole('button', { name: 'More about Server 1' });
    expect(within(toggle).getByText('Custom modpack')).toBeInTheDocument();
    // Play on the closed line opens it: the build is picked there.
    fireEvent.click(screen.getByRole('button', { name: /^Play on Server 1/ }));
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    const rows = await screen.findByRole('radiogroup', { name: 'Server modpack' });
    const panel = document.getElementById(toggle.getAttribute('aria-controls') ?? '');
    if (panel === null) throw new Error('no panel');
    expect(await within(rows).findByText('61 mods · 420.0 MiB')).toBeVisible();
    // The main build is advised and chosen; no version list for a server with builds.
    expect(within(rows).getByRole('radio', { name: /Full.*Recommended/ })).toBeChecked();
    expect(screen.queryByRole('combobox', { name: 'Version to play' })).toBeNull();

    fireEvent.click(within(panel).getByRole('button', { name: /^Play on Server 1/ }));
    const ask = await screen.findByRole('dialog', { name: 'Join the server' });
    expect(calls.some((c) => c.cmd === 'launch_game')).toBe(false);
    fireEvent.click(within(ask).getByRole('radio', { name: /Lite/ }));
    fireEvent.click(within(ask).getByRole('button', { name: 'Play' }));
    await waitFor(() => {
      const launch = calls.find((c) => c.cmd === 'launch_game');
      expect(launch?.args.request).toMatchObject({
        payload: { instanceId: 'build-2', server: 'play1.example.net', catalogServer: '1' },
      });
    });
    const asked = calls.filter((c) => c.cmd === 'monitor_build_instance').map((c) => c.args);
    expect(asked).toEqual([
      { id: '1', n: 1, accept: null, from: 'catalog' },
      { id: '1', n: 2, accept: version(2), from: 'catalog' },
    ]);
  });

  describe('a link to play', () => {
    const version = (n: number) => `0000000${String(n)}-0000-4000-8000-000000000000`;
    const build = (n: number, name: string, main: boolean) => ({
      n,
      name,
      kind: 'pack' as const,
      source: `pack-${String(n)}`,
      version: null,
      game: '1.21.1',
      loader: 'fabric' as const,
      weak: false,
      main,
      picture: null,
    });
    const linked = (listed = true) =>
      backend({
        pages: () =>
          onePage(listed ? [server('1', { verified: true, modded: true, buildCount: 2 })] : []),
        details: (id) => ({
          server: server(id, { verified: true, modded: true }),
          text: 'Survival with mods.',
          hours: [],
          versions: ['1.21.1'],
          category: 'survival',
          place: 3,
          builds: [build(1, 'Full', true), build(2, 'Lite', false)],
          join: { now: true, check: false, banned: [] },
        }),
        other: (cmd) => {
          if (cmd === 'monitor_build_facts') {
            return [
              { n: 1, version: version(1), mods: 146, bytes: 1024 },
              { n: 2, version: version(2), mods: 61, bytes: 1024 },
            ];
          }
          if (cmd === 'monitor_build_instance') {
            return { instanceId: 'build-2', ready: true, consent: null, preparing: false };
          }
          if (cmd === 'monitor_build_shortcut') return 'Server 1.url';
          return undefined;
        },
      });
    const show = (play: { build: number | null; from: string }) => ({
      id: '1',
      address: 'play1.example.net',
      play: { server: '1', ...play },
    });

    it('asks first, with the build it names, and trusts the server when ticked', async () => {
      const calls = linked();
      render(
        <MonitorView
          snapshot={snapshotFixture()}
          show={show({ build: 2, from: 'qr' })}
          onBack={() => undefined}
        />,
      );
      const ask = await screen.findByRole('dialog', { name: 'Join the server' });
      expect(within(ask).getByRole('radio', { name: /Lite/ })).toBeChecked();
      expect(calls.some((c) => c.cmd === 'monitor_build_instance')).toBe(false);
      // Its row stays in the answer though an ad carries its address.
      expect(queries(calls)[0]).toMatchObject({ search: 'play1.example.net', keep: '1' });
      fireEvent.click(within(ask).getByRole('checkbox', { name: 'Always join right away' }));
      await waitFor(() => {
        expect(within(ask).getByRole('button', { name: 'Play' })).toBeEnabled();
      });
      fireEvent.click(within(ask).getByRole('button', { name: 'Play' }));
      await waitFor(() => {
        expect(calls.some((c) => c.cmd === 'launch_game')).toBe(true);
      });
      expect(calls.filter((c) => c.cmd === 'monitor_build_instance').map((c) => c.args)).toEqual([
        { id: '1', n: 2, accept: version(2), from: 'qr' },
      ]);
      expect(calls.find((c) => c.cmd === 'monitor_build_step')?.args).toEqual({
        id: '1',
        step: 'trusted',
      });
      expect(JSON.parse(window.localStorage.getItem('servers.trusted') ?? '[]')).toMatchObject([
        { server: '1', build: 2, name: 'Server 1', buildName: 'Lite' },
      ]);
    });

    it('shows a server kept out of the catalog that its address does not find', async () => {
      const calls = linked(false);
      render(
        <MonitorView
          snapshot={snapshotFixture()}
          show={show({ build: 2, from: 'link' })}
          onBack={() => undefined}
        />,
      );
      const ask = await screen.findByRole('dialog', { name: 'Join the server' });
      expect(within(ask).getByRole('radio', { name: /Lite/ })).toBeChecked();
      expect(names()).toEqual(['Server 1']);
      expect(
        screen.queryByText('Nothing found. Try a different search or change the filters.'),
      ).toBeNull();
      expect(calls.filter((c) => c.cmd === 'monitor_server').map((c) => c.args)).toContainEqual({
        id: '1',
      });
    });

    it('counts down for a trusted server, and Cancel stops it', async () => {
      trust({ server: '1', build: 2, name: 'Server 1', buildName: 'Lite', address: 'x.example' });
      const calls = linked();
      render(
        <MonitorView
          snapshot={snapshotFixture()}
          show={show({ build: null, from: 'site' })}
          onBack={() => undefined}
        />,
      );
      const bar = await screen.findByRole('region', { name: 'Join now' });
      expect(within(bar).getByText('Joining in 3')).toBeInTheDocument();
      expect(screen.queryByRole('dialog')).toBeNull();
      fireEvent.click(within(bar).getByRole('button', { name: 'Cancel' }));
      expect(screen.queryByRole('region', { name: 'Join now' })).toBeNull();
      await waitFor(() => {
        expect(calls.find((c) => c.cmd === 'monitor_build_step')?.args).toEqual({
          id: '1',
          step: 'cancelled',
        });
      });
      expect(calls.some((c) => c.cmd === 'monitor_build_instance')).toBe(false);
    });

    it('joins a trusted server when the countdown ends', async () => {
      trust({ server: '1', build: 2, name: 'Server 1', buildName: 'Lite', address: 'x.example' });
      const calls = linked();
      vi.useFakeTimers({ shouldAdvanceTime: true });
      render(
        <MonitorView
          snapshot={snapshotFixture()}
          show={show({ build: 2, from: 'shortcut' })}
          onBack={() => undefined}
        />,
      );
      await screen.findByRole('region', { name: 'Join now' });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3100);
      });
      await waitFor(() => {
        expect(calls.some((c) => c.cmd === 'launch_game')).toBe(true);
      });
      expect(calls.filter((c) => c.cmd === 'monitor_build_instance').map((c) => c.args)).toEqual([
        { id: '1', n: 2, accept: null, from: 'shortcut' },
      ]);
    });

    it('asks again for another build than the trusted one, and makes a shortcut', async () => {
      trust({ server: '1', build: 2, name: 'Server 1', buildName: 'Lite', address: 'x.example' });
      const calls = linked();
      render(
        <MonitorView
          snapshot={snapshotFixture()}
          show={show({ build: 1, from: 'link' })}
          onBack={() => undefined}
        />,
      );
      const ask = await screen.findByRole('dialog', { name: 'Join the server' });
      expect(within(ask).getByRole('radio', { name: /Full/ })).toBeChecked();
      fireEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
      fireEvent.click(screen.getByRole('button', { name: 'Desktop shortcut' }));
      expect(await screen.findByText('“Server 1.url” is on the desktop.')).toBeInTheDocument();
      expect(calls.find((c) => c.cmd === 'monitor_build_shortcut')?.args).toEqual({
        id: '1',
        n: 1,
      });
    });
  });

  it('files a complaint about an opened server with its number filled in', async () => {
    backend({
      pages: () => onePage([server('12')]),
      details: (id) => ({
        server: server(id),
        text: 'Survival.',
        hours: [],
        versions: ['1.21.11'],
        category: 'survival',
        place: 1,
        builds: [],
        join: { now: false, check: false, banned: [] },
      }),
    });
    const asked: ReviewPrefill[] = [];
    const stop = onOpenReview((prefill) => asked.push(prefill));
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    fireEvent.click(await screen.findByRole('button', { name: 'More about Server 12' }));
    fireEvent.click(await screen.findByRole('button', { name: /^Report/ }));
    stop();
    expect(asked).toHaveLength(1);
    expect(asked[0]).toMatchObject({
      kind: 'bug',
      category: 'feed',
      subcategory: 'servers_catalog',
      listing: 12,
      logs: false,
      complaint: 'Server 12',
    });
    expect(asked[0]?.message).toContain('play12.example.net');
  });

  it('says when a server needs a licence, before anything downloads', async () => {
    const calls = backend({ pages: () => onePage([server('1', { licensed: true })]) });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    // The line's own Play opens it, where the answer is said.
    fireEvent.click(await screen.findByRole('button', { name: /^Play on Server 1/ }));
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(screen.getByRole('button', { name: 'More about Server 1' })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    // Closed by the player, it stays closed.
    fireEvent.click(screen.getByRole('button', { name: 'More about Server 1' }));
    expect(screen.getByRole('button', { name: 'More about Server 1' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    expect(calls.some((c) => c.cmd === 'create_instance' || c.cmd === 'install_instance')).toBe(
      false,
    );
  });

  it('says when the catalog is busy or away, and tries again', async () => {
    let answer: string | null = 'too_many';
    backend({ pages: () => answer ?? onePage([server('1')]) });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    expect(
      await screen.findByText('The catalog is busy right now. Try again in a minute.'),
    ).toBeVisible();
    answer = 'offline';
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText(/Couldn't load the catalog/)).toBeVisible();
    answer = null;
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('button', { name: 'More about Server 1' })).toBeVisible();
  });

  it('keeps the list in sight when the next answer fails, under a strip in place of the picture', async () => {
    backend({ pages: (query) => (query.online ? 'offline' : onePage([server('1')])) });
    const view = (network: 'online' | 'offline') => (
      <MonitorView snapshot={snapshotFixture({ network })} onBack={() => undefined} />
    );
    const { rerender } = render(view('online'));
    await screen.findByText('1–1 of 1');
    fireEvent.click(screen.getByRole('switch', { name: 'Online only' }));
    expect(await screen.findByRole('alert')).toHaveTextContent("Couldn't load the catalog");
    expect(screen.queryByRole('heading', { name: 'Couldn’t load this page' })).toBeNull();
    expect(names()).toEqual(['Server 1']);
    rerender(view('offline'));
    expect(screen.getByRole('alert')).toHaveTextContent('No internet');
    fireEvent.click(screen.getByRole('switch', { name: 'Online only' }));
    await waitFor(() => {
      expect(screen.queryByRole('alert')).toBeNull();
    });
  });

  it('offers to reset the filters when nothing fits', async () => {
    const calls = backend({
      pages: (query) => (query.online ? onePage([]) : onePage([server('1')])),
    });
    render(<MonitorView snapshot={snapshotFixture()} onBack={() => undefined} />);
    await screen.findByText('1–1 of 1');
    fireEvent.click(screen.getByRole('switch', { name: 'Online only' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Reset filters' }));
    await waitFor(() => {
      expect(queries(calls).at(-1)).toEqual(FIRST_QUERY);
    });
  });
});

describe('monitor helpers', () => {
  it('numbers the pages around the current one', () => {
    expect(pageNumbers(1, 1)).toEqual([1]);
    expect(pageNumbers(1, 42)).toEqual([1, 2, null, 42]);
    expect(pageNumbers(20, 42)).toEqual([1, null, 19, 20, 21, null, 42]);
    expect(pageNumbers(3, 4)).toEqual([1, 2, 3, 4]);
  });

  it('draws a day with gaps where the server did not answer', () => {
    const line = sparkline([
      { at: 1, up: true, online: 10 },
      { at: 2, up: false, online: null },
      { at: 3, up: true, online: null },
    ]);
    expect(line.points).toEqual([{ x: 0, y: 1 }, null, { x: 1, y: 0 }]);
    expect([line.min, line.max]).toEqual([0, 10]);
    expect(sparkline([]).points).toEqual([]);
  });
});
