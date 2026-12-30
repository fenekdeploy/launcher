import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { ServerAd } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { forgetServerAds } from '../feed/useServerAds';
import { forgetSharedServers } from '../friends/sharedServers';
import { addFavorite, favorites, forgetFavorites } from './favorites';
import { ServersView } from './ServersView';

function ad(id: string, overrides: Partial<ServerAd> = {}): ServerAd {
  return {
    id,
    name: `Server ${id}`,
    address: `play${id}.example.net`,
    text: `About server ${id}.`,
    version: '1.21.4',
    versions: ['1.21.11', '1.21.4'],
    icon: null,
    up: true,
    online: Number(id) * 10,
    max: 1000,
    startsAt: Number(id),
    endsAt: Math.floor(Date.now() / 1000) + 3600,
    weight: 10,
    erid: null,
    banner: null,
    licensed: null,
    tags: ['survival'],
    vetted: false,
    ...overrides,
  };
}

type Calls = { cmd: string; args: Record<string, unknown> }[];

/** Answers the ads of `servers` with `ads`, or fails while `fail` is set. */
function backend(ads: ServerAd[], fail = { on: false }): Calls {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    if (cmd === 'feed_server_ads') {
      if (fail.on) throw new Error('offline');
      return { ads, stale: false };
    }
    return null;
  });
  return calls;
}

/** The row `index` of `options`, which the test expects to be there. */
function row(options: HTMLElement[], index: number): HTMLElement {
  const found = options[index];
  if (found === undefined) throw new Error(`no row ${String(index)}`);
  return found;
}

function rows(): string[] {
  return within(screen.getByRole('listbox', { name: 'Advertised servers' }))
    .getAllByRole('option')
    .map((row) => row.querySelector('bdi')?.textContent ?? '');
}

afterEach(() => {
  cleanup();
  forgetServerAds();
  forgetSharedServers();
  forgetFavorites();
  window.localStorage.clear();
});

describe('ServersView', () => {
  it('opens at the server the feed asked for, else at the first', async () => {
    backend([ad('1'), ad('2'), ad('3')]);
    const asked = render(<ServersView snapshot={snapshotFixture()} initialServer="3" />);
    expect(await screen.findByRole('option', { name: /Server 3/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.getByRole('complementary', { name: 'Server 3' })).toBeVisible();
    asked.unmount();
    render(<ServersView snapshot={snapshotFixture()} initialServer="gone" />);
    expect(await screen.findByRole('option', { name: /Server 1/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('lists the servers of its own place and shows the first in full', async () => {
    const calls = backend([
      ad('1', {
        text: '<img src=x onerror=alert(1)>',
        erid: 'Abc123',
        licensed: true,
        vetted: true,
      }),
      ad('2', { up: false, online: null }),
    ]);
    render(<ServersView snapshot={snapshotFixture()} />);
    expect(await screen.findByRole('option', { name: /Server 1/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(calls.find((c) => c.cmd === 'feed_server_ads')?.args).toEqual({
      place: 'servers',
      refresh: false,
    });
    expect(rows()).toEqual(['Server 1', 'Server 2']);
    const card = screen.getByRole('complementary', { name: 'Server 1' });
    // The ad's text is text, never markup.
    expect(within(card).getByText('<img src=x onerror=alert(1)>')).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();
    expect(within(card).getByText('Ad token: Abc123')).toBeVisible();
    expect(within(card).getByText('Licensed players only')).toBeVisible();
    expect(within(card).getByText('Checked by the launcher')).toBeVisible();
    expect(screen.getByText('Offline')).toBeVisible();
    // The list shows the version Play starts, the range on hover; the mark, not the licence.
    const [first, second] = screen.getAllByRole('option');
    if (first === undefined) throw new Error('no rows');
    expect(first).toHaveTextContent('1.21.4');
    expect(first).toHaveTextContent('Checked by the launcher');
    expect(first).not.toHaveTextContent('Licensed players only');
    expect(within(first).getByTitle('The server accepts versions 1.21.4 – 1.21.11')).toBeVisible();
    expect(second).not.toHaveTextContent('Checked by the launcher');
    // No ad mark beside the title, no hint about the keys.
    expect(screen.getByRole('heading', { name: 'Servers' }).parentElement).not.toHaveTextContent(
      /^Servers.*Ad$/,
    );
    expect(screen.queryByText(/Enter goes to/)).toBeNull();
  });

  it('picks a server with the mouse and the keys, and Enter goes to Play', async () => {
    const calls = backend([ad('1'), ad('2'), ad('3')]);
    render(<ServersView snapshot={snapshotFixture()} />);
    const second = await screen.findByRole('option', { name: /Server 2/ });
    fireEvent.click(second);
    fireEvent.click(second);
    // Opening the card counts once, with the row's place in the service's order.
    expect(
      calls.filter((c) => c.cmd === 'feed_server_ad_event' && c.args.event === 'open'),
    ).toEqual([
      {
        cmd: 'feed_server_ad_event',
        args: { ad: '2', event: 'open', spot: { surface: 'list', position: 2 } },
      },
    ]);
    expect(second).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('complementary', { name: 'Server 2' })).toBeVisible();
    expect(screen.queryByRole('complementary', { name: 'Server 1' })).toBeNull();

    second.focus();
    fireEvent.keyDown(second, { key: 'ArrowDown' });
    const third = screen.getByRole('option', { name: /Server 3/ });
    expect(third).toHaveAttribute('aria-selected', 'true');
    expect(third).toHaveFocus();
    expect(third).toHaveAttribute('tabindex', '0');
    expect(second).toHaveAttribute('tabindex', '-1');
    fireEvent.keyDown(third, { key: 'ArrowDown' });
    expect(third).toHaveFocus();
    fireEvent.keyDown(third, { key: 'Home' });
    expect(screen.getByRole('option', { name: /Server 1/ })).toHaveFocus();
    fireEvent.keyDown(document.activeElement ?? third, { key: 'Enter' });
    const card = screen.getByRole('complementary', { name: 'Server 1' });
    expect(within(card).getByRole('button', { name: /^Play,/ })).toHaveFocus();
  });

  it('joins the chosen server on the chosen version', async () => {
    const ready = instanceFixture({ id: 'ready-1', versionId: '1.21.11', health: 'ready' });
    const calls = backend([ad('1')]);
    render(<ServersView snapshot={snapshotFixture({ instances: [ready] })} />);
    const card = await screen.findByRole('complementary', { name: 'Server 1' });
    fireEvent.change(within(card).getByRole('combobox', { name: 'Version to play' }), {
      target: { value: '1.21.11' },
    });
    fireEvent.click(within(card).getByRole('button', { name: 'Play, 1.21.11 · installed' }));
    await waitFor(() => {
      const launch = calls.find((c) => c.cmd === 'launch_game');
      expect(launch?.args.request).toMatchObject({
        payload: { instanceId: 'ready-1', server: 'play1.example.net', ad: '1' },
      });
    });
  });

  it('searches and orders, and says what it shows', async () => {
    backend([
      ad('1', { tags: ['pvp'], versions: ['1.21.4'] }),
      ad('2', { name: 'Северный Край' }),
      ad('3', { up: false, online: null }),
    ]);
    render(<ServersView snapshot={snapshotFixture()} />);
    await screen.findByRole('option', { name: /Server 1/ });

    expect(screen.queryByRole('radio', { name: 'By players' })).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'New' }));
    expect(rows()).toEqual(['Server 3', 'Северный Край', 'Server 1']);

    fireEvent.change(screen.getByRole('searchbox', { name: 'Server name or address' }), {
      target: { value: 'северный' },
    });
    expect(rows()).toEqual(['Северный Край']);
    expect(screen.getByText('Showing 1 of 1')).toBeVisible();

    // Too few ads to filter: no version or type select, only the search.
    expect(screen.queryByRole('combobox', { name: 'Version' })).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'Type' })).toBeNull();
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: '<script>' } });
    expect(screen.getByText('Nothing found. Try a different search.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    expect(rows()).toHaveLength(3);
  });

  it('sets off the first three places, which keep them in any order', async () => {
    backend(
      Array.from({ length: 5 }, (_, i) =>
        ad(String(i + 1), i === 1 ? { text: '<b onmouseover=alert(1)>Bold</b>' } : {}),
      ),
    );
    render(<ServersView snapshot={snapshotFixture()} />);
    await screen.findByRole('option', { name: /Server 1/ });
    const list = screen.getByRole('listbox', { name: 'Advertised servers' });
    const options = within(list).getAllByRole('option');
    expect(options.map((row) => row.getAttribute('data-place'))).toEqual([
      '1',
      '2',
      '3',
      null,
      null,
    ]);
    expect(within(row(options, 0)).getByTitle('1st place')).toHaveTextContent('1');
    expect(within(row(options, 2)).getByTitle('3rd place')).toBeVisible();
    // The text's first line shows in the row of a place, as text, never as markup.
    expect(within(row(options, 1)).getByText('<b onmouseover=alert(1)>Bold</b>')).toBeVisible();
    expect(list.querySelector('b')).toBeNull();
    expect(within(row(options, 3)).queryByText('About server 4.')).toBeNull();

    // The newest first: the places go with their servers.
    fireEvent.click(screen.getByRole('radio', { name: 'New' }));
    const newest = within(list).getAllByRole('option');
    expect(rows()).toEqual(['Server 5', 'Server 4', 'Server 3', 'Server 2', 'Server 1']);
    expect(newest.map((row) => row.getAttribute('data-place'))).toEqual([
      null,
      null,
      '3',
      '2',
      '1',
    ]);
    expect(within(row(newest, 4)).getByTitle('1st place')).toHaveTextContent('5');
  });

  it('shows 15 servers, and More servers opens the catalog and comes back', async () => {
    backend(Array.from({ length: 20 }, (_, i) => ad(String(i + 1))));
    render(<ServersView snapshot={snapshotFixture()} />);
    await screen.findAllByRole('option');
    expect(rows()).toHaveLength(15);
    expect(screen.getByText('Showing 15 of 20')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'More servers…' }));
    expect(screen.getByRole('heading', { name: 'Server catalog' })).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Servers' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'More servers…' })).toHaveFocus();
    });
  });

  it('adds a server for free from beside More servers, and Back comes here', async () => {
    backend([ad('1')]);
    render(<ServersView snapshot={snapshotFixture()} />);
    await screen.findAllByRole('option');
    fireEvent.click(screen.getByRole('button', { name: 'Add a server for free' }));
    expect(await screen.findByRole('heading', { name: 'Add a server' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Servers' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Add a server for free' })).toHaveFocus();
    });
  });

  it('says when the servers cannot be loaded, and tries again', async () => {
    const fail = { on: true };
    backend([ad('1')], fail);
    render(<ServersView snapshot={snapshotFixture()} />);
    const retry = await screen.findByRole('button', { name: 'Try again' });
    fail.on = false;
    fireEvent.click(retry);
    expect(await screen.findByRole('option', { name: /Server 1/ })).toBeVisible();
  });

  it('asks for the servers again when the internet is back', async () => {
    const fail = { on: true };
    backend([ad('1')], fail);
    const { rerender } = render(<ServersView snapshot={snapshotFixture({ network: 'offline' })} />);
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeVisible();
    fail.on = false;
    rerender(<ServersView snapshot={snapshotFixture({ network: 'online' })} />);
    expect(await screen.findByRole('option', { name: /Server 1/ })).toBeVisible();
  });

  it('says when there are no servers', async () => {
    backend([]);
    render(<ServersView snapshot={snapshotFixture()} />);
    expect(await screen.findByRole('heading', { name: 'No servers here yet' })).toBeVisible();
    expect(
      screen.getByRole('img', { name: 'A castle with a portal and players heading to it' }),
    ).toBeVisible();
    // The catalog is there even when no ad is, and leads the screen.
    expect(screen.getByRole('button', { name: 'Open the catalog' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Add a server for free' })).toBeVisible();
  });

  it('keeps a server in Favourites with the bookmark, and takes it out', async () => {
    backend([ad('1'), ad('2')]);
    render(<ServersView snapshot={snapshotFixture()} />);
    await screen.findAllByRole('option');
    expect(screen.getByRole('radio', { name: 'Favourites' })).toBeVisible();
    const card = screen.getByRole('complementary', { name: 'Server 1' });
    fireEvent.click(within(card).getByRole('button', { name: 'Add to favourites' }));
    expect(within(card).getByRole('button', { name: 'Remove from favourites' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    fireEvent.click(screen.getByRole('radio', { name: 'Favourites 1' }));
    const list = await screen.findByRole('listbox', { name: 'Favourite servers' });
    expect(within(list).getAllByRole('option')).toHaveLength(1);
    const kept = await screen.findByRole('complementary', { name: 'Server 1' });
    expect(await within(kept).findByRole('button', { name: /^Play/ })).toBeVisible();
    // Only ads say «Ad»; a favourite does not.
    expect(within(kept).queryByText('Ad')).toBeNull();
    fireEvent.click(within(kept).getByRole('button', { name: 'Remove from favourites' }));
    expect(
      await screen.findByRole('heading', { name: 'Your servers will live here' }),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Open the catalog' })).toBeVisible();
    expect(screen.getByRole('radio', { name: 'Favourites' })).toBeVisible();
  });

  it('keeps an ended ad by its name and address, or by the catalog when it is there', async () => {
    addFavorite({ kind: 'ad', id: '8' }, 'Ended', 'ended.example');
    addFavorite({ kind: 'ad', id: '9' }, 'Moved', 'Moved.example:25566');
    mockIPC((cmd, args) => {
      if (cmd === 'feed_server_ads') return { ads: [], stale: false };
      if (cmd === 'monitor_page') {
        const { query } = args as { query: { search: string } };
        const servers =
          query.search === 'Moved.example:25566'
            ? [
                { id: '41', name: 'Moved near', address: 'moved.example:255660' },
                { id: '42', name: 'Moved', address: 'moved.example:25566' },
              ]
            : [];
        return { servers, ads: [], total: servers.length, page: 1, pages: 1, moved: 0 };
      }
      if (cmd === 'monitor_server') {
        const { id } = args as { id: string };
        // The core refuses with its word, as a string.
        // eslint-disable-next-line @typescript-eslint/only-throw-error
        if (id !== '42') throw 'not_found';
        return {
          server: {
            id,
            name: 'Moved for real',
            address: 'moved.example:25566',
            oldest: '1.20',
            newest: '1.21.4',
            langs: [],
            tags: [],
            modded: false,
            verified: false,
            icon: null,
            banner: null,
            up: true,
            online: 5,
            max: 10,
            licensed: null,
            votes: 0,
            uptime: null,
            added: 0,
          },
          text: '',
          hours: [],
          versions: ['1.21.4', '1.20'],
          category: 'all',
          place: 1,
        };
      }
      return null;
    });
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 2' }));
    fireEvent.click(await screen.findByRole('option', { name: /Ended/ }));
    const ended = screen.getByRole('complementary', { name: 'Ended' });
    expect(
      await within(ended).findByText('This server isn’t on the list right now.'),
    ).toBeVisible();
    expect(within(ended).getByText('ended.example')).toBeVisible();
    // Gone: nothing to share, but it can still be copied or taken out.
    expect(within(ended).queryByRole('button', { name: /Share/ })).toBeNull();
    expect(within(ended).getByRole('button', { name: 'Remove from favourites' })).toBeVisible();

    fireEvent.click(await screen.findByRole('option', { name: /Moved for real/ }));
    const moved = screen.getByRole('complementary', { name: 'Moved for real' });
    expect(within(moved).getByRole('button', { name: /Open in the catalog/ })).toBeVisible();
    expect(favorites().map((one) => [one.server, one.name])).toEqual([
      [{ kind: 'listing', id: '42' }, 'Moved for real'],
      [{ kind: 'ad', id: '8' }, 'Ended'],
    ]);
  });

  it('searches the favourites too', async () => {
    backend([]);
    addFavorite({ kind: 'listing', id: '1' }, 'Alpha', 'alpha.example');
    addFavorite({ kind: 'listing', id: '2' }, 'Beta', 'beta.example');
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 2' }));
    fireEvent.change(screen.getByRole('searchbox'), {
      target: { value: 'BETA' },
    });
    const list = await screen.findByRole('listbox', { name: 'Favourite servers' });
    expect(
      within(list)
        .getAllByRole('option')
        .map((one) => one.textContent),
    ).toEqual([expect.stringContaining('Beta')]);
  });
});
