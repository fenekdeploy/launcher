import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  AppSnapshot,
  ChannelMark,
  Feed,
  FeedItem,
  FeedMarks,
  FeedPage,
  FeedSettings,
  FeedView as FeedAnswer,
  Note,
  NoteView,
  OurCard,
} from '../../lib/contracts';
import { loadLanguage, setLanguage, strings } from '../../lib/strings';
import { instanceFixture, ourCardFixture, snapshotFixture } from '../../test/fixtures';
import { FeedView } from './FeedView';
import { AD_FIRST } from './list';
import { forgetSeenDown } from './outageCells';
import { forgetOurs } from './ours';
import { pictureUrl } from './pictureUrl';

const SHA = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
/** The newest version: the first card of All. */
const NEWEST = 'Minecraft 26.4 Snapshot 4';

const newsCard: Feed['news'][number] = {
  id: 'n-a-new-mob',
  title: 'A new mob',
  date: '2026-10-10T08:00:00Z',
  summary: 'Meet it.',
  translated: true,
  translation: 'machine+ai',
  version: null,
  kind: null,
  image: null,
  imageWidth: null,
  imageHeight: null,
  url: 'https://www.minecraft.net/en-us/article/a-new-mob',
};

function feedFixture(overrides: Partial<Feed> = {}): Feed {
  return {
    format: 1,
    generated: '2026-10-19T12:00:00Z',
    lang: 'en',
    versions: [
      {
        id: 'j-26-4-snapshot-4',
        title: 'Minecraft 26.4 Snapshot 4',
        date: '2026-10-14T15:00:00Z',
        summary: 'New mobs and fixes.',
        translated: false,
        version: '26.4-snapshot-4',
        kind: 'snapshot',
        image: `img/${SHA}.jpg`,
        imageWidth: 1280,
        imageHeight: 720,
        url: null,
      },
      {
        id: 'j-26-3',
        title: 'Minecraft 26.3',
        date: '2026-09-01T10:00:00Z',
        summary: 'The release.',
        translated: false,
        version: '26.3',
        kind: 'release',
        image: null,
        imageWidth: null,
        imageHeight: null,
        url: null,
      },
    ],
    news: [newsCard],
    videos: [
      {
        id: 'dQw4w9WgXcQ',
        channelId: 'UCabcdefghijklmnopqrstuv',
        channel: 'Builder',
        title: 'A long video',
        date: '2026-10-18T09:00:00Z',
        short: false,
        image: 'yt/dQw4w9WgXcQ.jpg',
        imageTall: null,
        avatar: 'ya/UCabcdefghijklmnopqrstuv.jpg',
        duration: 754,
      },
      {
        id: 'shortshort1',
        channelId: 'UCabcdefghijklmnopqrstuv',
        channel: 'Builder',
        title: 'A short one',
        date: '2026-10-18T10:00:00Z',
        short: true,
        image: 'yt/shortshort1.jpg',
        imageTall: 'ys/shortshort1.jpg',
        avatar: 'ya/UCabcdefghijklmnopqrstuv.jpg',
        duration: null,
      },
    ],
    streams: [
      {
        login: 'some_streamer',
        name: 'Some Streamer',
        title: 'Building a castle',
        viewers: 1234,
        started: '2026-10-19T10:00:00Z',
        image: 'tw/some_streamer.jpg',
        avatar: 'ta/some_streamer.jpg',
      },
    ],
    cycle: {
      target: '26.4',
      snapshots: 4,
      pre: 0,
      rc: 0,
      released: false,
      stage: 'snapshot',
      latest: '26.4-snapshot-4',
      date: '2026-10-14T15:00:00Z',
    },
    latest: {
      release: { id: '26.3', kind: 'release', date: '2026-09-01T10:00:00Z' },
      snapshot: { id: '26.4-snapshot-4', kind: 'snapshot', date: '2026-10-14T15:00:00Z' },
    },
    events: [
      {
        id: 'build-contest',
        kind: 'other',
        title: 'Build contest',
        starts: '2026-10-25T10:00:00Z',
        ends: '2026-10-26T10:00:00Z',
        url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
        text: null,
        image: null,
      },
    ],
    announcements: [{ id: 'welcome', title: 'Welcome', text: 'Hello there.', url: null }],
    // The tip of the day is a card of its own; its test gives one.
    tip: null,
    ours: [],
    fetched: {},
    ...overrides,
  };
}

function noteFixture(original: boolean): Note {
  return {
    ...newsCard,
    translated: !original,
    title: original ? 'A new mob (original)' : 'A new mob',
    hero: null,
    heroWidth: null,
    heroHeight: null,
    lang: original ? 'en' : 'ru',
    action: null,
    button: null,
    blocks: [
      { t: 'h', level: 1, c: [{ text: 'The mob' }] },
      {
        t: 'p',
        c: [
          { text: '<img src=x onerror=alert(1)>' },
          { text: ' bold', b: true },
          { text: ' a link', href: 'https://www.minecraft.net/en-us' },
        ],
      },
      { t: 'ul', items: [[{ t: 'p', c: [{ text: 'first point' }] }]] },
      { t: 'img', src: `img/${SHA}.jpg`, alt: 'The mob in a forest' },
      { t: 'img', src: 'https://evil.example/x.jpg', alt: 'remote' },
    ],
  };
}

/** The newest version's whole note. */
function versionNote(): NoteView {
  const [card] = feedFixture().versions;
  if (!card) throw new Error('the fixture changed');
  return { note: { ...noteFixture(false), ...card, lang: 'en', blocks: [] }, stale: false };
}

function snapshotWith(feed: Partial<FeedSettings> = {}, more: Partial<AppSnapshot> = {}) {
  const base = snapshotFixture();
  return snapshotFixture({
    ...more,
    settings: { ...base.settings, startView: 'feed', feed: { ...base.settings.feed, ...feed } },
  });
}

type Handler = (args: Record<string, unknown>) => unknown;

/** What the service would page through for the default settings: no Shorts. */
function serviceItems(feed: Feed = feedFixture()): FeedItem[] {
  const [snapshot, release] = feed.versions;
  const [stream] = feed.streams;
  const [video] = feed.videos;
  if (!snapshot || !release || !stream || !video) throw new Error('the fixture changed');
  return [
    { type: 'stream', stream },
    { type: 'video', video },
    { type: 'note', note: snapshot },
    { type: 'note', note: newsCard },
    { type: 'note', note: release },
  ];
}

const PAGE = 2;

/** Pages of `items`, `PAGE` at a time, as the core answers `feed_page`. */
function pager(items: FeedItem[] = serviceItems()): Handler {
  return (args) => {
    const part = (item: FeedItem) =>
      item.type === 'note'
        ? item.note.id.startsWith('j-')
          ? 'versions'
          : 'news'
        : `${item.type}s`;
    const shown = items.filter((item) => args.filter === null || part(item) === args.filter);
    const start = typeof args.before === 'string' ? Number(args.before.slice(1)) : 0;
    const end = start + PAGE;
    const page: FeedPage = {
      items: shown.slice(start, end),
      next: end < shown.length ? `c${String(end)}` : null,
    };
    return page;
  };
}

/** The titles of the list's items, in order. */
/** The list once its first page is in: the feed's own cards show while it comes. */
async function listed(name: string) {
  await screen.findByRole('list', { name });
  await waitFor(() => {
    expect(screen.getByRole('list', { name })).not.toHaveAttribute('aria-busy');
  });
  return screen.getByRole('list', { name });
}

function titles(name: string) {
  return within(screen.getByRole('list', { name }))
    .getAllByRole('heading', { level: 3 })
    .map((h) => h.textContent);
}

function backend(overrides: Record<string, Handler> = {}, answer?: FeedAnswer) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  let marks: FeedMarks = { hidden: [], favorite: [] };
  mockIPC((cmd, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args });
    const override = overrides[cmd];
    if (override !== undefined) return override(args);
    switch (cmd) {
      case 'feed_get':
        return answer ?? { feed: feedFixture(), stale: false, problem: null, early: false };
      case 'feed_own_videos':
      case 'feed_own_streams':
        return [];
      case 'feed_marks':
        return marks;
      case 'feed_mark': {
        const channel = { kind: args.kind, id: args.id, name: args.name } as ChannelMark;
        const other = (list: ChannelMark[]) =>
          list.filter((m) => m.kind !== channel.kind || m.id !== channel.id);
        marks = {
          hidden: [...other(marks.hidden), ...(args.list === 'hidden' ? [channel] : [])],
          favorite: [...other(marks.favorite), ...(args.list === 'favorite' ? [channel] : [])],
        };
        return marks;
      }
      case 'feed_favorites':
        return { videos: [], streams: [] };
      case 'feed_watched':
      case 'feed_mod_updates':
        return [];
      case 'feed_server_ads':
        return { ads: [], stale: false };
      case 'feed_page':
        return pager()(args);
      case 'feed_note': {
        const view: NoteView = { note: noteFixture(args.original === true), stale: false };
        return view;
      }
      default:
        return null;
    }
  });
  return calls;
}

function show(snapshot: AppSnapshot = snapshotWith(), onOurAction = vi.fn()) {
  const onOpenInstallations = vi.fn();
  const onInstallVersion = vi.fn();
  const onOpenMods = vi.fn();
  const onPlay = vi.fn();
  const onOpenWorld = vi.fn();
  const onOpenAccounts = vi.fn();
  const onOpenBackups = vi.fn();
  const onOpenScreenshot = vi.fn();
  const onOpenScreenshots = vi.fn();
  const onOpenServers = vi.fn();
  render(
    <FeedView
      snapshot={snapshot}
      onOpenInstallations={onOpenInstallations}
      onInstallVersion={onInstallVersion}
      onOpenMods={onOpenMods}
      onPlay={onPlay}
      onOpenWorld={onOpenWorld}
      onOpenAccounts={onOpenAccounts}
      onOpenBackups={onOpenBackups}
      onOpenScreenshot={onOpenScreenshot}
      onOpenScreenshots={onOpenScreenshots}
      onOpenServers={onOpenServers}
      onOurAction={onOurAction}
    />,
  );
  return {
    onOurAction,
    onOpenInstallations,
    onInstallVersion,
    onOpenMods,
    onPlay,
    onOpenWorld,
    onOpenAccounts,
    onOpenBackups,
    onOpenScreenshot,
    onOpenScreenshots,
    onOpenServers,
  };
}

describe('FeedView', () => {
  afterEach(() => {
    setLanguage('en');
    forgetSeenDown();
  });

  it('shows the newest version first, one mixed mosaic and the updates', async () => {
    const calls = backend();
    const { onInstallVersion } = show();
    const hero = await screen.findByRole('article', { name: NEWEST });
    expect(within(hero).getByText('Snapshot')).toBeVisible();
    // It is the first card of the mosaic.
    const all = screen.getByRole('list', { name: 'All' });
    expect(within(all).getAllByRole('listitem')[0]).toContainElement(hero);
    fireEvent.click(within(hero).getByRole('button', { name: 'Install 26.4 Snapshot 4' }));
    expect(onInstallVersion).toHaveBeenCalledWith('26.4-snapshot-4');

    // Streams, videos and articles in one list, newest first, a page at a time.
    await listed('All');
    expect(titles('All')).toEqual([NEWEST, 'Building a castle', 'A long video']);
    const stream = screen.getByRole('button', {
      name: 'Watch Some Streamer live: Building a castle (1,234 viewers)',
    });
    expect(stream).toBeVisible();
    expect(screen.getByText('Live')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    // The newest version is the first card, not in the list again.
    await waitFor(() => {
      expect(titles('All')).toEqual([NEWEST, 'Building a castle', 'A long video', 'A new mob']);
    });
    expect(screen.queryByText('Machine-translated')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(await screen.findByText('That’s everything for now.')).toBeVisible();
    expect(titles('All')).toEqual([
      NEWEST,
      'Building a castle',
      'A long video',
      'A new mob',
      'Minecraft 26.3',
    ]);
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull();
    expect(calls.filter((c) => c.cmd === 'feed_page').map((c) => c.args)).toEqual([
      { filter: null, shortsOnly: false, before: null },
      { filter: null, shortsOnly: false, before: 'c2' },
      { filter: null, shortsOnly: false, before: 'c4' },
    ]);

    const side = screen.getByRole('complementary', { name: 'Updates, events and tips' });
    expect(within(side).getByText('Build contest')).toBeVisible();
    expect(within(side).getByText('Hello there.')).toBeVisible();
    // The update cycle is a line of Versions, not of the side panel.
    expect(within(side).queryByText(/Next: 26\.4/)).toBeNull();
    const chips = screen.getByRole('group', { name: 'What to show in the feed' });
    fireEvent.click(within(chips).getByRole('button', { name: 'Versions' }));
    expect(await screen.findByText(/Next: 26\.4 .* 4 snapshots/)).toBeVisible();
  });

  it('shows the tip of the day as a card of All that the player can hide', async () => {
    backend(
      {},
      {
        feed: feedFixture({ tip: 'Press F3 for coordinates.' }),
        stale: false,
        problem: null,
        early: false,
      },
    );
    show();
    const all = await listed('All');
    const tip = await within(all).findByRole('article', { name: 'Tip of the day' });
    expect(within(tip).getByText('Press F3 for coordinates.')).toBeVisible();
    // Not beside the feed any more: said once.
    const side = screen.getByRole('complementary', { name: 'Updates, events and tips' });
    expect(within(side).queryByText('Press F3 for coordinates.')).toBeNull();
    fireEvent.click(within(tip).getByRole('button', { name: /Tip of the day/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide the tip' }));
    expect(within(all).queryByText('Press F3 for coordinates.')).toBeNull();
  });

  it("shows the updates of the player's installations after the newest version in All", async () => {
    const instance = instanceFixture();
    const card = {
      instanceId: instance.id,
      foundAt: Math.floor(Date.now() / 1000),
      updates: [
        {
          path: 'mods/sodium.jar',
          projectId: 'sodium',
          title: 'Sodium',
          icon: null,
          fromNumber: '0.6.1',
          toVersionId: 'v2',
          toNumber: '0.6.2',
        },
      ],
      pack: null,
      keptAt: null,
    };
    const calls = backend({ feed_mod_updates: () => [card] });
    const { onOpenMods } = show(snapshotWith({}, { instances: [instance] }));
    await listed('All');
    const updates = await screen.findByRole('article', { name: /Updates available for .*: 1/ });
    const all = screen.getByRole('list', { name: 'All' });
    expect(within(all).getAllByRole('listitem')[1]).toContainElement(updates);
    fireEvent.click(within(updates).getByRole('button', { name: 'Details' }));
    expect(onOpenMods).toHaveBeenCalledWith(instance.id);
    // Hidden at once, and for the core.
    fireEvent.click(within(updates).getByRole('button', { name: /More: Updates available for/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: "Don't show for this installation" }));
    expect(
      screen.queryByRole('article', { name: /Updates available for/ }),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'feed_hide_mod_updates')?.args).toMatchObject({
        request: { payload: { instanceId: instance.id, scope: 'instance' } },
      });
    });
    // Not under the other filters.
    fireEvent.click(screen.getByRole('button', { name: 'Videos' }));
    expect(
      screen.queryByRole('article', { name: /Updates available for/ }),
    ).not.toBeInTheDocument();
  });

  it("pins a friend's world invite before everything under All", async () => {
    const me = { id: '00000000-0000-4000-8000-000000000001', nick: 'Me_Player' };
    const alex = { id: '00000000-0000-4000-8000-000000000002', nick: 'Alex' };
    const last = {
      id: 3,
      room: 'chat-1',
      sender: alex.id,
      body: '🌍 world AbCdEfGhIjKlMnOpQrStUv',
      created: Math.floor(Date.now() / 1000) - 60,
    };
    backend({
      friends_state: () => ({
        signedIn: true,
        connected: true,
        me,
        friends: [],
        incoming: [],
        outgoing: [],
        blocked: [],
        rooms: [
          {
            id: 'chat-1',
            kind: 'direct',
            name: '',
            owner: me.id,
            members: [me, alex],
            last,
            unread: 1,
          },
        ],
        unread: 1,
        visible: true,
        sanction: null,
        problem: null,
      }),
      worlds_rooms: () => [],
      worlds_preview: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw { code: 'NETWORK', message: 'Offline.', retryable: true };
      },
    });
    show();
    await listed('All');
    const invite = await screen.findByRole('article', { name: /Alex.* invited you to a world/ });
    const all = screen.getByRole('list', { name: 'All' });
    expect(within(all).getAllByRole('listitem')[0]).toContainElement(invite);
    fireEvent.click(screen.getByRole('button', { name: 'Videos' }));
    expect(screen.queryByRole('article', { name: /invites you/ })).not.toBeInTheDocument();
  });

  it('puts an outage first under All and in For you', async () => {
    backend({
      feed_outages: () => [{ service: 'sessions', since: new Date().toISOString() }],
    });
    show();
    await listed('All');
    const card = await screen.findByRole('article', {
      name: 'Servers that check for a licensed copy aren’t letting anyone in right now',
    });
    const all = screen.getByRole('list', { name: 'All' });
    expect(within(all).getAllByRole('listitem')[0]).toContainElement(card);
    fireEvent.click(screen.getByRole('button', { name: 'For you' }));
    const mine = await screen.findByRole('list', { name: 'For you' });
    expect(within(mine).getAllByRole('listitem')[0]).toContainElement(
      within(mine).getByRole('article', {
        name: 'Servers that check for a licensed copy aren’t letting anyone in right now',
      }),
    );
  });

  it("For you shows the player's own cards alone", async () => {
    const instance = instanceFixture({ displayName: 'Fabric 26.3' });
    const card = {
      instanceId: instance.id,
      foundAt: Math.floor(Date.now() / 1000),
      updates: [
        {
          path: 'mods/sodium.jar',
          projectId: 'sodium',
          title: 'Sodium',
          icon: null,
          fromNumber: '0.6.1',
          toVersionId: 'v2',
          toNumber: '0.6.2',
        },
      ],
      pack: null,
      keptAt: null,
    };
    backend({ feed_mod_updates: () => [card] });
    show(snapshotWith({}, { instances: [instance] }));
    await listed('All');
    fireEvent.click(screen.getByRole('button', { name: 'For you' }));
    expect(screen.getByRole('button', { name: 'For you' })).toHaveAttribute('aria-pressed', 'true');
    const mine = screen.getByRole('list', { name: 'For you' });
    expect(within(mine).getByRole('article', { name: /Continue playing/ })).toBeVisible();
    expect(within(mine).getByRole('article', { name: /Updates available for/ })).toBeVisible();
    expect(within(mine).queryByText('A new mob')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'All' }));
    await listed('All');
    expect(screen.queryByRole('list', { name: 'For you' })).not.toBeInTheDocument();
  });

  it('opens on the configured default feed tab and saves lastTab when set to last', async () => {
    const calls = backend();
    show(snapshotWith({ startTab: 'last', lastTab: 'mine' }));
    await screen.findByRole('button', { name: 'For you' });
    expect(screen.getByRole('button', { name: 'For you' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'News' }));
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.cmd === 'set_app_settings' &&
            (c.args.request as { payload?: { feed?: { lastTab?: string } } }).payload?.feed
              ?.lastTab === 'news',
        ),
      ).toBe(true);
    });
  });

  it('puts friends cards past the first three after the first cards of All', async () => {
    const incoming = ['Req_1', 'Req_2', 'Req_3', 'Req_4', 'Req_5'].map((nick, n) => ({
      id: `r${String(n)}`,
      nick,
      at: 10 - n,
      online: false,
      playing: null,
    }));
    backend({
      friends_state: () => ({
        signedIn: true,
        connected: true,
        me: { id: 'me', nick: 'Me_Player' },
        friends: [],
        incoming,
        outgoing: [],
        blocked: [],
        rooms: [],
        unread: 0,
        visible: true,
        sanction: null,
        problem: null,
      }),
      worlds_rooms: () => [],
    });
    show();
    await listed('All');
    await screen.findByRole('article', { name: /Req_1/ });
    const titles = within(screen.getByRole('list', { name: 'All' }))
      .getAllByRole('article')
      .map((card) => card.getAttribute('aria-labelledby'))
      .map((id) => document.getElementById(id ?? '')?.textContent ?? '');
    const at = (nick: string) => titles.findIndex((title) => title.includes(nick));
    // The first three lead; the other two come after the feed's own cards.
    expect([at('Req_1'), at('Req_2'), at('Req_3')].every((n) => n >= 0 && n < 5)).toBe(true);
    expect(at('Req_4')).toBeGreaterThan(at('Req_3') + 1);
    expect(at('Req_5')).toBe(at('Req_4') + 1);
  });

  it('For you says what will come when there is nothing yet', async () => {
    backend();
    show(snapshotWith({ forYouChannels: false, forYouTip: false }));
    await listed('All');
    fireEvent.click(screen.getByRole('button', { name: 'For you' }));
    expect(
      screen.getByText(
        'Updates to your mods, news from your friends and reminders about your worlds will show up here.',
      ),
    ).toBeVisible();
  });

  it('asks for no update cards when they are off', async () => {
    const calls = backend();
    show(snapshotWith({ modUpdates: false }));
    await listed('All');
    expect(calls.some((c) => c.cmd === 'feed_mod_updates')).toBe(false);
  });

  it('puts a server ad a few tiles down in All, and not in the other parts', async () => {
    const ad = {
      id: '7',
      name: 'Northern Land',
      address: 'play.example.net',
      text: 'Survival with clans.',
      version: '26.3',
      versions: ['26.3'],
      icon: null,
      up: null,
      online: null,
      max: null,
      startsAt: null,
      endsAt: Math.floor(Date.now() / 1000) + 3600,
      weight: 10,
      erid: null,
      banner: null,
      licensed: null,
      tags: [],
      vetted: false,
    };
    const [video] = feedFixture().videos;
    if (!video) throw new Error('the fixture changed');
    const videos: FeedItem[] = Array.from({ length: 12 }, (_, i) => ({
      type: 'video',
      video: { ...video, id: `v${String(i)}`, title: `Video ${String(i)}` },
    }));
    const calls = backend({
      feed_server_ads: (args) => ({ ads: args.place === 'feed' ? [ad] : [], stale: false }),
      feed_page: () => ({ items: videos, next: null }),
    });
    show();
    const list = await listed('All');
    const tile = await within(list).findByRole('article', { name: 'Ad: Northern Land' });
    // Not at the top, where the Servers tile stands: the tile AD_FIRST, the newest
    // version counted.
    expect(tile.closest('[role="listitem"]')).toBe(within(list).getAllByRole('listitem')[AD_FIRST]);
    expect(calls.find((c) => c.cmd === 'feed_server_ads' && c.args.place === 'feed')?.args).toEqual(
      {
        place: 'feed',
        refresh: false,
      },
    );
    fireEvent.click(screen.getByRole('button', { name: 'Videos' }));
    await listed('Videos');
    expect(screen.queryByRole('article', { name: 'Ad: Northern Land' })).toBeNull();
  });

  it('asks for the next page by itself as the end of the list comes near', async () => {
    const watched: ((entries: { isIntersecting: boolean }[]) => void)[] = [];
    class Watcher {
      constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
        watched.push(callback);
      }
      observe() {}
      disconnect() {}
    }
    vi.stubGlobal('IntersectionObserver', Watcher);
    try {
      const calls = backend();
      show();
      await listed('All');
      // No button: the list loads more on its own.
      expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull();
      // The list can start again while the feed settles, leaving an earlier
      // watcher behind, so the newest one is told until the page comes.
      await waitFor(() => {
        watched.at(-1)?.([{ isIntersecting: true }]);
        expect(titles('All')).toContain('A new mob');
      });
      expect(calls.filter((c) => c.cmd === 'feed_page').at(-1)?.args).toEqual({
        filter: null,
        shortsOnly: false,
        before: 'c2',
      });
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('says when more cannot be loaded, and tries again', async () => {
    let fail = true;
    const pages = pager();
    backend({
      feed_page: (args) => {
        if (args.before !== null && fail) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw 'offline';
        }
        return pages(args);
      },
    });
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Show more' }));
    expect(await screen.findByText('Couldn’t load more of the feed.')).toBeVisible();
    fail = false;
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(titles('All')).toContain('A new mob');
    });
  });

  it('loads pictures only from the feed protocol', async () => {
    backend();
    show();
    await listed('All');
    const sources = Array.from(document.querySelectorAll('img'), (img) => img.getAttribute('src'));
    expect(sources.length).toBeGreaterThan(0);
    // Previews, upright Shorts and channel pictures: never anything else.
    for (const src of sources) expect(src).toMatch(/^feed:\/\/localhost\/(img|yt|ys|tw|ya|ta)\//);
    expect(pictureUrl('yt/../../settings.json')).toBeNull();
    expect(pictureUrl('https://evil.example/x.jpg')).toBeNull();
    expect(pictureUrl(`img/${SHA}.jpg`)).toBe(`feed://localhost/img/${SHA}.jpg`);
    // Upright Short previews and channel pictures.
    for (const path of [
      'ys/shortshort1.jpg',
      'ya/UCabcdefghijklmnopqrstuv.jpg',
      'ta/some_streamer.jpg',
    ]) {
      expect(pictureUrl(path)).toBe(`feed://localhost/${path}`);
    }
    for (const bad of [
      'ya/some_streamer.jpg',
      'ya/UCabcdefghijklmnopqrstu.jpg',
      'ta/Some.jpg',
      'ys/../x.jpg',
      'ga/some_streamer.jpg',
    ]) {
      expect(pictureUrl(bad)).toBeNull();
    }
  });

  it('filters by kind with the chips', async () => {
    const calls = backend();
    show();
    const chips = await screen.findByRole('group', { name: 'What to show in the feed' });
    expect(
      within(chips)
        .getAllByRole('button')
        .map((b) => b.textContent),
    ).toEqual(['All', 'For you', 'Versions', 'News', 'Videos', 'Streams']);
    fireEvent.click(within(chips).getByRole('button', { name: 'News' }));
    expect(within(chips).getByRole('button', { name: 'News' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    await listed('News');
    expect(titles('News')).toEqual(['A new mob']);
    fireEvent.click(within(chips).getByRole('button', { name: 'Videos' }));
    await listed('Videos');
    expect(titles('Videos')).toEqual(['A long video']);
    expect(screen.queryByRole('button', { name: /Some Streamer live/ })).toBeNull();
    expect(
      calls
        .filter((c) => c.cmd === 'feed_page')
        .map((c) => c.args.filter)
        .slice(-2),
    ).toEqual(['news', 'videos']);
  });

  it('shows the feed the core has when pages cannot be fetched, as the settings say', async () => {
    backend({
      feed_page: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw 'not_found';
      },
    });
    show(snapshotWith({ snapshots: false, shorts: true, hidden: ['streams', 'news'] }));
    // Without snapshots, the newest version is the release, first in the list.
    expect(await screen.findByRole('button', { name: 'Install 26.3' })).toBeVisible();
    await listed('All');
    expect(titles('All')).toEqual(['Minecraft 26.3', 'A short one', 'A long video']);
    const list = screen.getByRole('list', { name: 'All' });
    expect(within(list).getAllByText('Shorts').length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull();
    expect(screen.queryByRole('region', { name: 'Update cycle' })).toBeNull();
    const chips = screen.getByRole('group', { name: 'What to show in the feed' });
    // With Shorts shown, they have a chip of their own.
    expect(
      within(chips)
        .getAllByRole('button')
        .map((b) => b.textContent),
    ).toEqual(['All', 'For you', 'Versions', 'Videos', 'Shorts']);
    fireEvent.click(within(chips).getByRole('button', { name: 'Shorts' }));
    await listed('Shorts');
    expect(titles('Shorts')).toEqual(['A short one']);
  });

  it('asks the core for Shorts alone under their chip', async () => {
    const calls = backend();
    show(snapshotWith({ shorts: true }));
    const chips = await screen.findByRole('group', { name: 'What to show in the feed' });
    fireEvent.click(within(chips).getByRole('button', { name: 'Shorts' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_page').at(-1)?.args).toEqual({
        filter: 'videos',
        shortsOnly: true,
        before: null,
      });
    });
  });

  it('opens a note and renders its blocks as text, never as HTML', async () => {
    const calls = backend();
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Show more' }));
    fireEvent.click(await screen.findByRole('button', { name: 'A new mob' }));
    const dialog = await screen.findByRole('dialog', { name: 'A new mob' });
    expect(await within(dialog).findByText('<img src=x onerror=alert(1)>')).toBeVisible();
    expect(dialog.querySelector('img[src="x"]')).toBeNull();
    expect(within(dialog).getByRole('heading', { level: 3, name: 'The mob' })).toBeVisible();
    expect(within(dialog).getByText('bold').tagName).toBe('STRONG');
    expect(within(dialog).getByText('first point')).toBeVisible();
    expect(within(dialog).getByRole('img', { name: 'The mob in a forest' })).toHaveAttribute(
      'src',
      `feed://localhost/img/${SHA}.jpg`,
    );
    expect(within(dialog).queryByRole('img', { name: 'remote' })).toBeNull();
    expect(dialog.querySelector('a, script, iframe')).toBeNull();

    // Links go to the core, which opens them in the browser.
    fireEvent.click(within(dialog).getByRole('button', { name: 'a link' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'feed_open_link')?.args).toEqual({
        url: 'https://www.minecraft.net/en-us',
      });
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Open on minecraft.net' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_open_link').at(-1)?.args).toEqual({
        url: 'https://www.minecraft.net/en-us/article/a-new-mob',
      });
    });

    // A machine translation says who made it and shows its original on request.
    expect(within(dialog).getByText('Machine translation, proofread by AI')).toBeInTheDocument();
    const original = within(dialog).getByRole('button', { name: 'Original' });
    expect(original).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(original);
    expect(original).toHaveAttribute('aria-pressed', 'true');
    expect(await screen.findByRole('dialog', { name: 'A new mob (original)' })).toBeInTheDocument();
    expect(within(dialog).queryByText('Machine translation, proofread by AI')).toBeNull();
    expect(calls.filter((c) => c.cmd === 'feed_note').map((c) => c.args)).toEqual([
      { id: 'n-a-new-mob', original: false },
      { id: 'n-a-new-mob', original: true },
    ]);

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('says when a note cannot be loaded', async () => {
    backend({
      feed_note: () => {
        // The core rejects with the problem's name, a plain string.
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw 'offline';
      },
    });
    show();
    fireEvent.click(await screen.findByRole('button', { name: NEWEST }));
    const dialog = await screen.findByRole('dialog', { name: NEWEST });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'Can’t reach the feed. Check your internet connection.',
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('plays videos and streams through the core', async () => {
    const calls = backend();
    show();
    // A video's length is in its name: the chip on its picture is only a picture.
    fireEvent.click(
      await screen.findByRole('button', { name: 'Watch “A long video” by Builder (12:34)' }),
    );
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Watch Some Streamer live: Building a castle (1,234 viewers)',
      }),
    );
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_play').map((c) => c.args)).toEqual([
        { kind: 'yt', id: 'dQw4w9WgXcQ', title: 'Video' },
        { kind: 'twitch', id: 'some_streamer', title: 'Video' },
      ]);
    });
  });

  it('shows the videos played from the feed as watched', async () => {
    const calls = backend();
    show();
    const play = await screen.findByRole('button', { name: /^Watch “A long video”/ });
    const tile = play.closest('article');
    if (tile === null) throw new Error('no tile');
    expect(within(tile).queryByText('Watched')).toBeNull();
    expect(calls.filter((c) => c.cmd === 'feed_watched')).toHaveLength(1);
    fireEvent.click(play);
    expect(await within(tile).findByText('Watched')).toBeVisible();
    cleanup();
    // The core remembers them, so they show so when the feed opens again.
    backend({ feed_watched: () => ['dQw4w9WgXcQ'] });
    show();
    const again = (await screen.findByRole('button', { name: /^Watch “A long video”/ })).closest(
      'article',
    );
    if (again === null) throw new Error('no tile');
    expect(await within(again).findByText('Watched')).toBeVisible();
  });

  it('asks for the live streams again every few minutes: ended ones leave, new ones come under Streams', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const [stream] = feedFixture().streams;
      if (!stream) throw new Error('the fixture changed');
      const later = {
        login: 'ph1lza',
        name: 'Ph1LzA',
        title: 'Hardcore day 1',
        viewers: 50,
        started: '2026-10-19T11:30:00Z',
        image: null,
        avatar: null,
      };
      let live = [stream];
      const calls = backend({
        feed_page: (args) =>
          args.filter === 'streams'
            ? {
                items: live.map((item): FeedItem => ({ type: 'stream', stream: item })),
                next: null,
              }
            : pager()(args),
      });
      show();
      await listed('All');
      expect(titles('All')).toEqual([NEWEST, 'Building a castle', 'A long video']);
      // Ended, a stream leaves the mixed list; that list shows only the
      // most watched few, so a new one waits for Refresh there.
      live = [later];
      await vi.advanceTimersByTimeAsync(3 * 60 * 1000);
      await waitFor(() => {
        expect(titles('All')).toEqual([NEWEST, 'A long video']);
      });
      expect(
        calls.filter((c) => c.cmd === 'feed_page' && c.args.filter === 'streams'),
      ).toHaveLength(1);
      expect(calls.filter((c) => c.cmd === 'feed_own_streams').length).toBeGreaterThanOrEqual(2);
      // Under the Streams chip new ones come in too.
      const chips = screen.getByRole('group', { name: 'What to show in the feed' });
      fireEvent.click(within(chips).getByRole('button', { name: 'Streams' }));
      await listed('Streams');
      expect(titles('Streams')).toEqual(['Hardcore day 1']);
      live = [
        {
          ...stream,
          login: 'newcomer',
          name: 'Newcomer',
          title: 'Speedrun',
          started: '2026-10-19T12:00:00Z',
        },
        later,
      ];
      await vi.advanceTimersByTimeAsync(3 * 60 * 1000);
      await waitFor(() => {
        expect(titles('Streams')).toEqual(['Speedrun', 'Hardcore day 1']);
      });
    } finally {
      vi.useRealTimers();
    }
  });

  it('hides a channel from a tile’s menu, and Undo brings it back', async () => {
    const calls = backend();
    show();
    await listed('All');
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    fireEvent.click(await screen.findByRole('button', { name: 'More: A long video' }));
    const menu = screen.getByRole('menu');
    expect(
      within(menu)
        .getAllByRole('menuitem')
        .map((item) => item.textContent),
    ).toEqual(['Copy link', 'Show Builder first', 'Don’t show Builder']);
    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Don’t show Builder' }));
    expect(await screen.findByText('Builder won’t show up in the feed anymore.')).toBeVisible();
    expect(screen.queryByRole('button', { name: /^Watch “A long video”/ })).toBeNull();
    expect(calls.find((c) => c.cmd === 'feed_mark')?.args).toEqual({
      kind: 'youtube',
      id: 'UCabcdefghijklmnopqrstuv',
      name: 'Builder',
      list: 'hidden',
    });
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(await screen.findByRole('button', { name: /^Watch “A long video”/ })).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'feed_mark').at(-1)?.args.list).toBeNull();
  });

  it('shows the favourite channels’ videos and streams first', async () => {
    const old = {
      id: 'oldvideo001',
      channelId: 'UCzzzzzzzzzzzzzzzzzzzzzz',
      channel: 'Loved',
      title: 'An old favourite',
      date: '2026-01-01T00:00:00Z',
      short: false,
      image: null,
      imageTall: null,
      avatar: null,
      duration: null,
    };
    backend({
      feed_marks: () => ({
        hidden: [],
        favorite: [{ kind: 'youtube', id: 'UCzzzzzzzzzzzzzzzzzzzzzz', name: 'Loved' }],
      }),
      feed_favorites: () => ({ videos: [old], streams: [] }),
    });
    show();
    await listed('All');
    await waitFor(() => {
      expect(titles('All')[1]).toBe('An old favourite');
    });
    const tile = screen
      .getByRole('button', { name: /^Watch “An old favourite”/ })
      .closest('article');
    expect(tile).not.toBeNull();
    if (tile !== null) expect(within(tile).getByText('Favorite')).toBeVisible();
    // Taken off, it goes back to its own place at once.
    fireEvent.click(screen.getByRole('button', { name: 'More: An old favourite' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Stop showing Loved first' }));
    await waitFor(() => {
      expect(titles('All')[1]).toBe('Building a castle');
    });
  });

  it('copies a stream’s link', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    backend();
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'More: Building a castle' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Copy link' }));
    expect(writeText).toHaveBeenCalledWith('https://www.twitch.tv/some_streamer');
    expect(await screen.findByText('Link copied.')).toBeVisible();
  });

  it('adds a Twitch channel from the header', async () => {
    const calls = backend({
      feed_streamers: () => [],
      feed_add_streamer: () => [{ login: 'ph1lza', name: 'Ph1LzA' }],
    });
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Add a channel' }));
    const dialog = screen.getByRole('dialog', { name: 'Add a channel' });
    expect(within(dialog).getByRole('radio', { name: 'YouTube' })).toBeChecked();
    fireEvent.change(within(dialog).getByLabelText('Channel link, @handle or channel ID'), {
      target: { value: 'https://www.twitch.tv/ph1lza' },
    });
    expect(within(dialog).getByRole('radio', { name: 'Twitch' })).toBeChecked();
    const before = calls.filter((c) => c.cmd === 'feed_own_streams').length;
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add' }));
    expect(await screen.findByText('Ph1LzA has been added to the feed.')).toBeVisible();
    expect(calls.find((c) => c.cmd === 'feed_add_streamer')?.args).toEqual({
      input: 'https://www.twitch.tv/ph1lza',
    });
    expect(screen.queryByRole('dialog', { name: 'Add a channel' })).toBeNull();
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_own_streams').length).toBeGreaterThan(before);
    });
  });

  it('says why a channel from the header was not added', async () => {
    backend({
      feed_channels: () => [],
      feed_add_channel: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw 'not_found';
      },
    });
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Add a channel' }));
    const dialog = screen.getByRole('dialog', { name: 'Add a channel' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add' }));
    expect(await within(dialog).findByRole('alert')).toBeVisible();
    fireEvent.change(within(dialog).getByRole('textbox'), { target: { value: '@nobody' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(within(dialog).getByRole('alert')).toHaveTextContent(strings.feed.problems.not_found);
    });
    fireEvent.keyDown(within(dialog).getByRole('textbox'), { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Add a channel' })).toBeNull();
  });

  it('says when a video cannot be opened', async () => {
    backend({
      feed_play: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        throw 'server';
      },
    });
    show();
    fireEvent.click(await screen.findByRole('button', { name: /^Watch “A long video”/ }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'The feed sent back something unexpected.',
    );
  });

  it('shows the copy kept on disk when offline, and errors in words', async () => {
    backend({}, { feed: feedFixture(), stale: true, problem: 'offline', early: false });
    show();
    expect(await screen.findByText(/Can’t reach the feed/)).toBeVisible();
    expect(await screen.findByRole('list', { name: 'All' })).toBeVisible();
  });

  it('shows the copy on disk at once, then asks for the fresh feed', async () => {
    const calls = backend({
      feed_get: (args) => ({
        feed: feedFixture(),
        stale: false,
        problem: null,
        early: args.early === true,
      }),
    });
    show();
    await listed('All');
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_get').map((c) => c.args)).toEqual([
        { refresh: false, early: true },
        { refresh: false, early: false },
      ]);
    });
  });

  it('shows the feed’s own cards while the first page comes, and the page takes their place', async () => {
    // Pages asked for after the answer is known (a slow runner can ask late) get it at once.
    const waiting: ((page: FeedPage) => void)[] = [];
    let answered: FeedPage | null = null;
    backend({
      feed_page: () =>
        new Promise<FeedPage>((resolve) => {
          if (answered === null) waiting.push(resolve);
          else resolve(answered);
        }),
    });
    show();
    const list = await screen.findByRole('list', { name: 'All' });
    expect(list).toHaveAttribute('aria-busy', 'true');
    expect(screen.queryByText('Loading the feed…')).toBeNull();
    expect(titles('All')).toContain('A long video');
    const fresh = { ...newsCard, id: 'n-fresh-from-the-page', title: 'Fresh from the page' };
    const page: FeedPage = {
      items: [{ type: 'note', note: fresh }, ...serviceItems()],
      next: null,
    };
    answered = page;
    for (const answer of waiting) answer(page);
    await listed('All');
    expect(titles('All')).toContain('Fresh from the page');
  });

  it('comes back as it was left, without loading again', async () => {
    const calls = backend();
    show();
    await listed('All');
    const chips = screen.getByRole('group', { name: 'What to show in the feed' });
    fireEvent.click(within(chips).getByRole('button', { name: 'Videos' }));
    await listed('Videos');
    const pages = calls.filter((c) => c.cmd === 'feed_page').length;
    // Another screen, and back: the same chip and cards at once, no grey cards.
    cleanup();
    show();
    expect(screen.getByRole('list', { name: 'Videos' })).toBeVisible();
    expect(screen.queryByText('Loading the feed…')).toBeNull();
    expect(titles('Videos')).toEqual(['A long video']);
    // Back to All: kept too.
    fireEvent.click(
      within(screen.getByRole('group', { name: 'What to show in the feed' })).getByRole('button', {
        name: 'All',
      }),
    );
    expect(titles('All')).toEqual([NEWEST, 'Building a castle', 'A long video']);
    // Within a minute the lists are not asked for again.
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_get').length).toBeGreaterThanOrEqual(2);
    });
    expect(calls.filter((c) => c.cmd === 'feed_page')).toHaveLength(pages);
  });

  it('keeps the cards on Refresh: new ones come in first, and a note says what came', async () => {
    const items = serviceItems();
    let paged = items;
    backend({ feed_page: (args) => pager(paged)(args) });
    show();
    await listed('All');
    const refresh = screen.getByRole('button', { name: 'Refresh' });
    fireEvent.click(refresh);
    expect(await screen.findByText('The feed is up to date: nothing new.')).toBeVisible();
    // Nothing new is still a success.
    expect(await screen.findByRole('button', { name: 'Refreshed' })).toBeVisible();
    expect(titles('All')).toEqual([NEWEST, 'Building a castle', 'A long video']);
    // The arrows turn for a moment at least; then it takes a press again.
    await waitFor(() => {
      expect(refresh).not.toHaveAttribute('aria-disabled');
    });

    const [video] = feedFixture().videos;
    if (!video) throw new Error('the fixture changed');
    const fresh = {
      ...video,
      id: 'fresh123456',
      title: 'A fresh video',
      date: '2026-10-19T13:00:00Z',
    };
    paged = [{ type: 'video', video: fresh }, ...items];
    fireEvent.click(refresh);
    expect(await screen.findByText('The feed is updated: 1 new post.')).toBeVisible();
    expect(titles('All')).toEqual([NEWEST, 'A fresh video', 'Building a castle', 'A long video']);
    // The new card comes in with a motion; the others stay as they were.
    const cell = (title: string) => screen.getByRole('article', { name: title }).parentElement;
    expect(cell('A fresh video')).toHaveClass('arrived');
    expect(cell('A long video')).not.toHaveClass('arrived');
  });

  it('says Try again, not Refreshed, when the service fails, and refreshes on the next press', async () => {
    let down = false;
    backend({
      feed_page: (args) => {
        if (down) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw 'offline';
        }
        return pager()(args);
      },
    });
    show();
    await listed('All');
    down = true;
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    expect(await screen.findByText('Couldn’t refresh the feed.')).toBeVisible();
    const retry = await screen.findByRole('button', { name: 'Try again' });
    expect(screen.queryByRole('button', { name: 'Refreshed' })).toBeNull();
    expect(screen.queryByText('Refreshed')).toBeNull();
    // The cards stay.
    expect(titles('All')).toEqual([NEWEST, 'Building a castle', 'A long video']);

    down = false;
    fireEvent.click(retry);
    expect(await screen.findByText('The feed is up to date: nothing new.')).toBeVisible();
    expect(await screen.findByRole('button', { name: 'Refreshed' })).toBeVisible();
  });

  it('says why there is no feed, and asks again on Refresh', async () => {
    let fail = true;
    const calls = backend({
      feed_get: () => {
        if (fail) {
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw 'offline';
        }
        return { feed: feedFixture(), stale: false, problem: null, early: false };
      },
    });
    show();
    expect(await screen.findByRole('alert')).toHaveTextContent('Can’t reach the feed.');
    fail = false;
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    expect(await screen.findByRole('list', { name: 'All' })).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'feed_get').at(-1)?.args).toEqual({
      refresh: true,
      early: false,
    });
  });

  it('shows empty parts in words', async () => {
    backend(
      { feed_page: () => ({ items: [], next: null }) },
      {
        feed: feedFixture({ versions: [], news: [], videos: [], streams: [], cycle: null }),
        stale: false,
        problem: null,
        early: false,
      },
    );
    show(snapshotWith({}, { instances: [] }));
    expect(await screen.findByText('Nothing here yet.')).toBeVisible();
    // The newest release still has its card, with Install.
    const release = screen.getByRole('article', { name: 'Minecraft 26.3' });
    expect(within(release).getByRole('button', { name: 'Install 26.3' })).toBeVisible();
    const chips = screen.getByRole('group', { name: 'What to show in the feed' });
    fireEvent.click(within(chips).getByRole('button', { name: 'News' }));
    expect(await screen.findByText('No patch notes or news here yet.')).toBeVisible();
    fireEvent.click(within(chips).getByRole('button', { name: 'Videos' }));
    expect(await screen.findByText('No videos yet.')).toBeVisible();
    fireEvent.click(within(chips).getByRole('button', { name: 'Streams' }));
    expect(await screen.findByText('No one is streaming Minecraft right now.')).toBeVisible();
  });

  it('leaves Play for the installation played last to the launch bar', async () => {
    const calls = backend();
    const played = instanceFixture({
      id: '11111111-2222-4333-8444-555555555555',
      displayName: 'Creative',
      health: 'ready',
      lastPlayedAt: '2026-10-18T12:00:00Z',
    });
    show(snapshotWith({}, { instances: [played] }));
    await listed('All');
    expect(screen.queryByRole('region', { name: 'Continue playing' })).toBeNull();
    expect(screen.queryByText(/Creative/)).toBeNull();
    expect(screen.queryByText(/Last played/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Play' })).toBeNull();
    expect(calls.some((c) => c.cmd === 'launch_game')).toBe(false);
  });

  it('shows videos of the player’s own channels', async () => {
    backend({
      feed_own_videos: () => [
        {
          id: 'ownvideo123',
          channelId: 'UCzzzzzzzzzzzzzzzzzzzzzz',
          channel: 'Mine',
          title: 'My build',
          date: '2026-10-17T09:00:00Z',
          short: false,
          image: null,
          imageTall: null,
          avatar: null,
          duration: null,
        },
      ],
    });
    show();
    await listed('All');
    // It waits until the pages reach its time, so the order holds.
    expect(screen.queryByRole('button', { name: 'Watch “My build” by Mine' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(await screen.findByRole('button', { name: 'Watch “My build” by Mine' })).toBeVisible();
    expect(titles('All')).toEqual([
      NEWEST,
      'Building a castle',
      'A long video',
      'My build',
      'A new mob',
    ]);
  });

  it('streams of the player’s own Twitch channels go in the list', async () => {
    backend({
      feed_own_streams: () => [
        {
          login: 'ph1lza',
          name: 'Ph1LzA',
          title: 'Hardcore day 1',
          viewers: 50,
          started: '2026-10-19T11:00:00Z',
          image: null,
          avatar: null,
        },
      ],
    });
    show();
    await listed('All');
    expect(
      await screen.findByRole('button', { name: 'Watch Ph1LzA live: Hardcore day 1 (50 viewers)' }),
    ).toBeVisible();
    expect(titles('All')[1]).toBe('Hardcore day 1');
  });

  it('a version’s note plays that version where it is installed, and installs it elsewhere', async () => {
    const calls = backend({ feed_note: versionNote });
    const ready = instanceFixture({
      id: '11111111-2222-4333-8444-555555555555',
      versionId: '26.4-snapshot-4',
      health: 'ready',
    });
    show(snapshotWith({}, { instances: [ready] }));
    const hero = await screen.findByRole('article', { name: NEWEST });
    expect(within(hero).getByRole('button', { name: 'Play 26.4 Snapshot 4' })).toBeVisible();
    fireEvent.click(within(hero).getByRole('button', { name: NEWEST }));
    const dialog = await screen.findByRole('dialog', { name: NEWEST });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Play 26.4 Snapshot 4' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'launch_game')?.args).toMatchObject({
        request: { payload: { instanceId: ready.id } },
      });
    });
  });

  it('a version’s whole note shows the wide picture of its article in a frame kept from the start', async () => {
    const WIDE = 'b'.repeat(64);
    const versionCard = feedFixture().versions[0];
    let answer: (view: NoteView) => void = () => undefined;
    backend({
      feed_note: () =>
        new Promise<NoteView>((resolve) => {
          answer = resolve;
        }),
    });
    show();
    const card = await screen.findByRole('article', { name: NEWEST });
    fireEvent.click(within(card).getByRole('button', { name: NEWEST }));
    const dialog = await screen.findByRole('dialog', { name: NEWEST });
    const picture = () => dialog.querySelector('img');
    const frame = () => picture()?.parentElement ?? dialog.querySelector('[style*="aspect-ratio"]');
    expect(versionCard?.image).toBe(`img/${SHA}.jpg`);
    // The frame stands empty while the note comes: no square picture swapped for a wide one.
    expect(picture()).toBeNull();
    const shape = frame()?.getAttribute('style');
    expect(shape).toContain('aspect-ratio');
    const view = versionNote();
    answer({
      ...view,
      note: { ...view.note, hero: `img/${WIDE}.jpg`, heroWidth: 1170, heroHeight: 500 },
    });
    await waitFor(() => {
      expect(picture()).toHaveAttribute('src', `feed://localhost/img/${WIDE}.jpg`);
    });
    expect(frame()?.getAttribute('style')).toBe(shape);
  });

  it('a version’s note installs it, or opens the installation not ready yet', async () => {
    backend({ feed_note: versionNote });
    const { onInstallVersion } = show();
    const hero = await screen.findByRole('article', { name: NEWEST });
    fireEvent.click(within(hero).getByRole('button', { name: NEWEST }));
    let dialog = await screen.findByRole('dialog', { name: NEWEST });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Install 26.4 Snapshot 4' }));
    expect(onInstallVersion).toHaveBeenCalledWith('26.4-snapshot-4');
    cleanup();

    const half = instanceFixture({
      id: '11111111-2222-4333-8444-666666666666',
      versionId: '26.4-snapshot-4',
      health: 'not_installed',
    });
    const { onOpenInstallations } = show(snapshotWith({}, { instances: [half] }));
    fireEvent.click(await screen.findByRole('button', { name: NEWEST }, { timeout: 2000 }));
    dialog = await screen.findByRole('dialog', { name: NEWEST });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Install 26.4 Snapshot 4' }));
    expect(onOpenInstallations).toHaveBeenCalledWith(half.id);
  });

  it('has one pill pressed at a time, All at first', async () => {
    backend();
    show();
    const pills = await screen.findByRole('group', { name: 'What to show in the feed' });
    const pressed = () =>
      within(pills)
        .getAllByRole('button')
        .filter((pill) => pill.getAttribute('aria-pressed') === 'true')
        .map((pill) => pill.textContent);
    expect(pressed()).toEqual(['All']);
    fireEvent.click(within(pills).getByRole('button', { name: 'Streams' }));
    expect(pressed()).toEqual(['Streams']);
    await listed('Streams');
    // The newest version leads All only.
    expect(screen.queryByRole('article', { name: NEWEST })).toBeNull();
    // Updates, events and tips show under All only.
    expect(screen.queryByRole('complementary', { name: 'Updates, events and tips' })).toBeNull();
  });

  it('keeps the feed’s order in the mosaic: newest version, then each card as it came', async () => {
    backend({ feed_page: pager(serviceItems()) });
    show();
    const list = await listed('All');
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    await screen.findByRole('button', { name: 'A new mob' });
    // Each card is a list item of the one list, in the DOM in feed order.
    const cards = within(list).getAllByRole('listitem');
    expect(
      cards.map((card) => within(card).getByRole('heading', { level: 3 }).textContent),
    ).toEqual([NEWEST, 'Building a castle', 'A long video', 'A new mob']);
    for (const card of cards) expect(card.parentElement).toBe(list);
  });

  it('stands Shorts upright with their own picture, else the wide one', async () => {
    const feed = feedFixture();
    const [video, short] = feed.videos;
    if (!video || !short) throw new Error('the fixture changed');
    const noTall = { ...short, id: 'shortshort2', title: 'No tall one', imageTall: null };
    backend({
      feed_page: () => ({
        items: [
          { type: 'video', video: short },
          { type: 'video', video: noTall },
          { type: 'video', video },
        ],
        next: null,
      }),
    });
    show(snapshotWith({ shorts: true }));
    const card = (title: string) => {
      const found = screen.getByRole('button', { name: new RegExp(`^Watch “${title}”`) });
      const article = found.closest('article');
      if (article === null) throw new Error('no card');
      return article;
    };
    await screen.findByRole('button', { name: /^Watch “No tall one”/ });
    const picture = (title: string) =>
      card(title).querySelector('[style*="aspect-ratio"] > img')?.getAttribute('src');
    expect(picture('A short one')).toBe('feed://localhost/ys/shortshort1.jpg');
    expect(picture('No tall one')).toBe('feed://localhost/yt/shortshort1.jpg');
    expect(card('A short one').querySelector('[style*="aspect-ratio"]')).toHaveStyle({
      aspectRatio: String(9 / 16),
    });
    expect(within(card('A short one')).getAllByText('Shorts').length).toBeGreaterThan(0);
    // A Short has no length chip; a video with a length has one.
    expect(within(card('A short one')).queryByText(/^\d+:\d\d$/)).toBeNull();
    expect(within(card('A long video')).getByText('12:34')).toHaveAttribute('dir', 'ltr');
  });

  it('marks a stream live in sentence case, with its viewers', async () => {
    backend();
    show();
    const stream = (
      await screen.findByRole('button', { name: /^Watch Some Streamer live/ })
    ).closest('article');
    if (stream === null) throw new Error('no card');
    const live = within(stream).getByText('Live');
    expect(live.textContent).toBe('Live');
    expect(live.closest('[aria-hidden="true"]')).not.toBeNull();
    expect(within(stream).getByText('1,234')).toBeInTheDocument();
    expect(within(stream).getByText('Stream')).toBeVisible();
    expect(within(stream).getByText('now')).toBeVisible();
  });

  it('draws a letter for a channel without a picture, the picture otherwise', async () => {
    const [stream] = feedFixture().streams;
    if (!stream) throw new Error('the fixture changed');
    backend({
      feed_page: () => ({
        items: [
          { type: 'stream', stream: { ...stream, login: 'no_face', name: 'nobody', avatar: null } },
          { type: 'stream', stream },
        ],
        next: null,
      }),
    });
    show();
    const card = (name: RegExp) => {
      const article = screen.getByRole('button', { name }).closest('article');
      if (article === null) throw new Error('no card');
      return article;
    };
    await screen.findByRole('button', { name: /^Watch nobody live/ });
    const bare = card(/^Watch nobody live/);
    expect(within(bare).getByText('N')).toHaveAttribute('aria-hidden', 'true');
    const faced = card(/^Watch Some Streamer live/);
    expect(Array.from(faced.querySelectorAll('img'), (img) => img.getAttribute('src'))).toContain(
      'feed://localhost/ta/some_streamer.jpg',
    );
    // Patch notes come from Minecraft, news from Minecraft.net.
    const newest = screen.getByRole('article', { name: NEWEST });
    expect(within(newest).getByText('Minecraft')).toBeVisible();
  });

  it('reads right to left', async () => {
    await loadLanguage('ar');
    setLanguage('ar');
    backend();
    show();
    expect(document.documentElement.dir).toBe('rtl');
    expect(await screen.findByRole('heading', { level: 2, name: 'الموجز' })).toBeVisible();
    const chips = screen.getByRole('group', { name: 'ما يُعرض في الموجز' });
    expect(within(chips).getByRole('button', { name: 'الكل' })).toBeVisible();
    // A version's name reads in the language's own direction: "26.4 سنابشوت 4" from the right.
    expect((await screen.findAllByText('26.4 سنابشوت 4'))[0]).toHaveAttribute('dir', 'auto');
  });
});

describe('FeedView: our own news', () => {
  afterEach(() => {
    setLanguage('en');
    forgetSeenDown();
    forgetOurs();
    cleanup();
  });

  const banner = ourCardFixture({
    id: 'l-rtx',
    mode: 'banner',
    title: 'Minecraft with ray tracing',
    action: { kind: 'link', url: 'https://www.nvidia.com/drivers' },
    button: 'Get drivers',
    more: true,
    article: true,
  });
  const pinned = ourCardFixture({
    id: 'l-pinned',
    mode: 'pinned',
    important: true,
    title: 'Try ray tracing',
    action: { kind: 'rtx' },
    button: 'Try it',
    unless: 'rtx',
  });
  const article = ourCardFixture({
    id: 'l-article',
    mode: 'article',
    title: 'What is new in the launcher',
    // Newer than the list's first page.
    date: '2026-10-20T08:00:00Z',
    article: true,
  });
  const ourNoteView = (id: string): NoteView => ({
    note: {
      ...noteFixture(false),
      id,
      title: 'Minecraft with ray tracing',
      translated: false,
      kind: null,
      version: null,
      url: null,
      blocks: [
        { t: 'p', c: [{ text: 'See ', href: 'https://www.nvidia.com/drivers' }] },
        { t: 'yt', id: 'dQw4w9WgXcQ' },
      ],
      action: { kind: 'rtx' },
      button: 'Try it',
    },
    stale: false,
  });
  const withOurs = (ours: OurCard[], os = 'windows') =>
    backend({
      feed_get: () => ({ feed: feedFixture({ ours }), stale: false, problem: null, early: false }),
      feed_note: (args) => ourNoteView(String(args.id)),
      get_app_info: () => ({ os }),
    });

  it('shows a banner over the mosaic, its site beside a link, and its article', async () => {
    const calls = withOurs([banner]);
    show();
    const row = await screen.findByRole('article', { name: 'Minecraft with ray tracing' });
    expect(within(row).getByText('New in the launcher')).toBeVisible();
    // A link names the site it opens, as its ASCII host.
    expect(within(row).getByText('www.nvidia.com')).toBeVisible();
    expect(within(row).getByRole('button', { name: /Get drivers/ })).toHaveAttribute(
      'title',
      'Opens www.nvidia.com in your browser',
    );
    // A banner is no tile of the mosaic.
    expect(screen.getByRole('list', { name: 'All' })).not.toContainElement(row);
    fireEvent.click(within(row).getByRole('button', { name: /Get drivers/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'feed_open_our_link')?.args).toEqual({
        id: 'l-rtx',
        url: 'https://www.nvidia.com/drivers',
      });
    });
    // Never through the feed's own narrow link path.
    expect(calls.some((c) => c.cmd === 'feed_open_link')).toBe(false);

    fireEvent.click(within(row).getByRole('button', { name: 'More' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('Launcher news')).toBeVisible();
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Watch video' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'feed_play')?.args).toMatchObject({
        kind: 'yt',
        id: 'dQw4w9WgXcQ',
      });
    });
    // A link in our article goes the same way, with the article's id.
    fireEvent.click(within(dialog).getByRole('button', { name: 'See' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'feed_open_our_link')).toHaveLength(2);
    });
  });

  it('pins a card, runs its action and hides it from its menu', async () => {
    withOurs([pinned]);
    const { onOurAction } = show();
    const card = await screen.findByRole('article', { name: 'Try ray tracing' });
    expect(screen.getByRole('list', { name: 'All' })).toContainElement(card);
    fireEvent.click(within(card).getByRole('button', { name: /Try it/ }));
    expect(onOurAction).toHaveBeenCalledWith({ kind: 'rtx' });
    fireEvent.click(within(card).getByRole('button', { name: /More:/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Hide' }));
    await waitFor(() => {
      expect(screen.queryByRole('article', { name: 'Try ray tracing' })).toBeNull();
    });
  });

  it('leaves out a card whose condition holds or that is for another system', async () => {
    withOurs([pinned, { ...banner, systems: ['macos'] }]);
    show(snapshotWith({}, { instances: [instanceFixture({ rtx: { mode: 'demo' } as never })] }));
    await listed('All');
    expect(screen.queryByRole('article', { name: 'Try ray tracing' })).toBeNull();
    expect(screen.queryByRole('article', { name: 'Minecraft with ray tracing' })).toBeNull();
  });

  it('puts our article among the news and opens an openOnce one by itself once', async () => {
    withOurs([{ ...article, openOnce: true }]);
    show();
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByRole('button', { name: /Try it/ })).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    const list = await listed('All');
    const tile = within(list).getByRole('heading', { name: 'What is new in the launcher' });
    expect(within(list).getByText('Fenek')).toBeVisible();
    expect(tile).toBeVisible();
    cleanup();
    // Not again.
    withOurs([{ ...article, openOnce: true }]);
    show();
    await listed('All');
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
