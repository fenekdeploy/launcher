import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { MonitorDetails, ServerAd } from '../../lib/contracts';
import type { SharedServer } from '../../lib/serverShare';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import type { ServerPlay } from '../feed/useServerPlay';
import type { GameForInvites } from './InviteCard';
import { ServerShareCard } from './ServerShareCard';
import { forgetSharedServers } from './sharedServers';

const LISTING: MonitorDetails = {
  server: {
    id: '1042',
    name: 'Sky Example',
    address: 'sky.example.org:25570',
    oldest: '1.20',
    newest: '1.21.4',
    langs: ['en'],
    tags: [],
    modded: false,
    verified: true,
    icon: null,
    banner: null,
    up: true,
    online: 310,
    max: 2000,
    licensed: false,
    votes: 3,
    uptime: 99,
    added: 0,
    buildCount: 0,
  },
  text: 'Islands.',
  hours: [],
  versions: ['1.21.4', '1.20'],
  category: 'skyblock',
  place: 1,
  builds: [],
  join: { now: false, check: false, banned: [] },
};

const AD: ServerAd = {
  id: '77',
  name: 'Ad Example',
  address: 'ad.example.com',
  text: 'Mini games every day.',
  version: '1.21.11',
  versions: ['1.21.11', '1.20'],
  icon: null,
  up: true,
  online: 900,
  max: 2000,
  startsAt: 0,
  endsAt: Math.floor(Date.now() / 1000) + 3600,
  weight: 1,
  erid: null,
  banner: null,
  licensed: true,
  tags: [],
  vetted: false,
};

function backend({ feedOff = false, gone = false } = {}) {
  const asked: string[] = [];
  mockIPC((cmd, args) => {
    asked.push(cmd);
    if (cmd === 'monitor_server') {
      // The core refuses with its word, as a string.
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (gone) throw 'not_found';
      return { ...LISTING, server: { ...LISTING.server, id: (args as { id: string }).id } };
    }
    if (cmd === 'feed_server_ads') {
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (feedOff) throw 'disabled';
      const { place } = args as { place: string };
      return { ads: place === 'feed' ? [AD] : [], stale: false };
    }
    return null;
  });
  return asked;
}

function game(): {
  game: GameForInvites;
  play: ReturnType<typeof vi.fn>;
  open: ReturnType<typeof vi.fn>;
} {
  const play = vi.fn(() => Promise.resolve());
  const open = vi.fn();
  const serverPlay = {
    play,
    view: () => ({
      working: false,
      blocked: false,
      inGame: false,
      label: 'Play',
      hint: '1.21.4 to download',
      error: null,
    }),
    working: false,
    running: false,
    idle: true,
    clearError: () => undefined,
  } as unknown as ServerPlay;
  return {
    game: {
      invite: null,
      instances: [instanceFixture()],
      running: false,
      openWorld: () => undefined,
      servers: { snapshot: snapshotFixture(), play: serverPlay, open },
    },
    play,
    open,
  };
}

function card(server: SharedServer, g: GameForInvites, mine = false) {
  return <ServerShareCard server={server} from="Kira_Mine" mine={mine} game={g} />;
}

afterEach(() => {
  cleanup();
  forgetSharedServers();
});

describe('ServerShareCard', () => {
  it('shows a catalog server as the catalog says, with Play and Open', async () => {
    backend();
    const g = game();
    render(card({ kind: 'listing', id: '1042' }, g.game));
    expect(screen.getByText('Loading the server…')).toBeVisible();
    expect(await screen.findByText('Sky Example')).toBeVisible();
    expect(screen.getByText('Kira_Mine invited you to a server')).toBeVisible();
    expect(screen.getByText('sky.example.org:25570')).toBeVisible();
    expect(screen.getByText('310 of 2,000 online')).toBeVisible();
    expect(screen.getByText('1.20 – 1.21.4')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /^Play/ }));
    expect(g.play).toHaveBeenCalledWith(
      { key: 'share:1042', address: 'sky.example.org:25570', licensed: false, ad: null },
      '1.21.4',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Open' }));
    expect(g.open).toHaveBeenCalledWith({ kind: 'listing', id: '1042' }, 'sky.example.org:25570');
  });

  it('finds an ad among the live ads, without an «Ad» mark', async () => {
    backend();
    const g = game();
    render(card({ kind: 'ad', id: '77' }, g.game));
    expect(await screen.findByText('Ad Example')).toBeVisible();
    expect(screen.queryByText('Ad')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /^Play/ }));
    expect(g.play).toHaveBeenCalledWith(
      { key: 'share:a77', address: 'ad.example.com', licensed: true, ad: '77' },
      '1.21.11',
    );
  });

  it('says the server is not listed when it is gone or the feed is off', async () => {
    backend({ gone: true });
    const first = render(card({ kind: 'listing', id: '5' }, game().game));
    expect(await screen.findByText("This server isn't in the list right now.")).toBeVisible();
    expect(screen.queryByRole('button')).toBeNull();
    first.unmount();
    forgetSharedServers();
    backend({ feedOff: true });
    render(card({ kind: 'ad', id: '77' }, game().game));
    expect(await screen.findByText("This server isn't in the list right now.")).toBeVisible();
  });

  it('shows the sender only the server, and asks once for several cards', async () => {
    const asked = backend();
    const g = game();
    render(
      <>
        {card({ kind: 'listing', id: '1042' }, g.game, true)}
        {card({ kind: 'listing', id: '1042' }, g.game, true)}
      </>,
    );
    expect(await screen.findAllByText('Sky Example')).toHaveLength(2);
    expect(screen.getAllByText('Server invite')).toHaveLength(2);
    expect(screen.queryByRole('button')).toBeNull();
    await waitFor(() => {
      expect(asked.filter((cmd) => cmd === 'monitor_server')).toHaveLength(1);
    });
  });
});
