import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { GameServer } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { forgetServerAds } from '../feed/useServerAds';
import { forgetSharedServers } from '../friends/sharedServers';
import { addFavorite, favorites, forgetFavorites, removeFavorite } from './favorites';
import { forgetGameServers } from './gameServers';
import { ServersView } from './ServersView';

// A 64×64 PNG's first bytes, as the core lets through.
const PICTURE = 'iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAA';

type Calls = { cmd: string; args: Record<string, unknown> }[];

/** A core with the game's shared list `servers`, changed as the real one does. */
function core(servers: GameServer[], on = true, statuses: Record<string, unknown> = {}) {
  const calls: Calls = [];
  const list = [...servers];
  const view = () => ({ on, servers: on ? list.map((one) => ({ ...one })) : [], full: false });
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (cmd === 'feed_server_ads') return { ads: [], stale: false };
    if (cmd === 'game_servers') return view();
    if (cmd === 'edit_game_servers') {
      if (!on) throw new Error('The shared server list for the game is turned off.');
      const payload = (given.request as { payload: Record<string, unknown> }).payload;
      const add = payload.add as { name: string; address: string } | undefined;
      const rename = payload.rename as { name: string; address: string } | undefined;
      const move = payload.move as { to: number; address: string } | undefined;
      const at = (address: string) =>
        list.findIndex((one) => one.address.toLowerCase() === address.toLowerCase());
      if (rename !== undefined) {
        const one = list[at(rename.address)];
        if (one !== undefined)
          one.name = rename.name.trim() === '' ? 'Minecraft Server' : rename.name;
      } else if (move !== undefined) {
        const [one] = list.splice(at(move.address), 1);
        if (one !== undefined) list.splice(move.to, 0, one);
      } else if (add !== undefined) {
        if (!list.some((one) => one.address.toLowerCase() === add.address.toLowerCase()))
          list.push({ name: add.name, address: add.address });
      } else {
        const key = String(payload.remove).toLowerCase();
        const at = list.findIndex((one) => one.address.toLowerCase() === key);
        if (at >= 0) list.splice(at, 1);
      }
      return view();
    }
    if (cmd === 'game_server_status')
      return statuses[String(given.address)] ?? { state: 'unknown' };
    if (cmd === 'mods_check') return [];
    if (cmd === 'launch_game') return { runId: 'r1' };
    return null;
  });
  return { calls, list };
}

function names(): string[] {
  return within(screen.getByRole('listbox', { name: 'Favourite servers' }))
    .getAllByRole('option')
    .map((one) => one.querySelector('bdi')?.textContent ?? '');
}

const survival = instanceFixture({
  id: '11111111-1111-4111-8111-111111111111',
  displayName: 'Survival',
  versionId: '1.21.10',
  health: 'ready',
  lastPlayedAt: '2026-11-13T10:00:00Z',
});
const old = instanceFixture({
  id: '22222222-2222-4222-8222-222222222222',
  displayName: 'Old days',
  versionId: '1.12.2',
  health: 'ready',
  lastPlayedAt: '2026-11-01T10:00:00Z',
});
const own = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Own settings',
  health: 'ready',
  ownGameSettings: true,
  lastPlayedAt: '2026-11-14T10:00:00Z',
});

afterEach(() => {
  cleanup();
  forgetServerAds();
  forgetSharedServers();
  forgetFavorites();
  forgetGameServers();
  window.localStorage.clear();
});

describe('Favourites with the game’s server list', () => {
  it('shows the game’s servers in its order, a bookmarked one once, then other bookmarks', async () => {
    addFavorite({ kind: 'listing', id: '7' }, 'Example Craft', 'play.example.com');
    addFavorite({ kind: 'listing', id: '8' }, 'Only bookmarked', 'only.example.com');
    core([
      { name: '§aHome §lwith§r friends', address: 'home.example.net:25566', icon: PICTURE },
      { name: 'Example Craft in game', address: 'PLAY.example.com' },
      { name: '‮evil<b>name</b>\u0007', address: 'evil.example' },
      { name: '', address: 'c0de@coded.example:25570?room=r1' },
    ]);
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 5' }));
    await screen.findByRole('listbox', { name: 'Favourite servers' });
    await waitFor(() => {
      expect(names()).toEqual([
        'Home with friends',
        'Example Craft',
        'evil<b>name</b>',
        'Minecraft Server',
        'Only bookmarked',
      ]);
    });
    // Text, never markup; the picture only as a PNG data address.
    expect(document.querySelector('b')).toBeNull();
    const picture = screen.getAllByRole('option')[0]?.querySelector('img');
    expect(picture?.getAttribute('src')).toBe(`data:image/png;base64,${PICTURE}`);
    // A 26.4 address shows no code.
    expect(screen.getAllByText('coded.example:25570')[0]).toBeVisible();
    expect(screen.queryByText(/c0de/)).toBeNull();
  });

  it('plays a game server from the installation last used for it, else the latest', async () => {
    const { calls } = core([{ name: 'Home', address: 'c0de@home.example:25566' }]);
    const snapshot = snapshotFixture({ instances: [old, survival, own] });
    const first = render(<ServersView snapshot={snapshot} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    const card = await screen.findByRole('complementary', { name: 'Home' });
    const select = within(card).getByRole('combobox', { name: 'Installation to play' });
    // Only ready installations that share the list, the latest first.
    expect(
      within(select)
        .getAllByRole('option')
        .map((one) => one.textContent),
    ).toEqual(['Survival · 1.21.10', 'Old days · 1.12.2']);
    expect(select).toHaveValue(survival.id);
    fireEvent.change(select, { target: { value: old.id } });
    fireEvent.click(within(card).getByRole('button', { name: /^Play, Old days/ }));
    await waitFor(() => {
      expect(calls.find((one) => one.cmd === 'launch_game')).toBeDefined();
    });
    expect(calls.find((one) => one.cmd === 'launch_game')?.args).toMatchObject({
      request: { payload: { instanceId: old.id, server: 'c0de@home.example:25566' } },
    });
    // No catalog or ad number goes with it.
    const payload = (
      calls.find((one) => one.cmd === 'launch_game')?.args.request as {
        payload: Record<string, unknown>;
      }
    ).payload;
    expect(payload.catalog).toBeUndefined();
    expect(payload.ad).toBeUndefined();
    first.unmount();
    render(<ServersView snapshot={snapshot} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    const again = await screen.findByRole('complementary', { name: 'Home' });
    expect(within(again).getByRole('combobox')).toHaveValue(old.id);
  });

  it('says when no installation can join', async () => {
    core([{ name: 'Home', address: 'home.example' }]);
    render(<ServersView snapshot={snapshotFixture({ instances: [own] })} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    const card = await screen.findByRole('complementary', { name: 'Home' });
    expect(within(card).getByText(/No ready installation uses/)).toBeVisible();
    expect(within(card).queryByRole('button', { name: /^Play/ })).toBeNull();
  });

  it('takes a game server out of the game with its bookmark', async () => {
    const { calls, list } = core([
      { name: 'Home', address: 'home.example' },
      { name: 'Mini', address: 'mini.example' },
    ]);
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 2' }));
    const card = await screen.findByRole('complementary', { name: 'Home' });
    fireEvent.click(
      within(card).getByRole('button', { name: 'Remove from favourites and from the game' }),
    );
    await waitFor(() => {
      expect(names()).toEqual(['Mini']);
    });
    expect(list.map((one) => one.address)).toEqual(['mini.example']);
    expect(calls.find((one) => one.cmd === 'edit_game_servers')?.args).toMatchObject({
      request: { payload: { remove: 'home.example' } },
    });
  });

  it('links a bookmark both ways', async () => {
    const { list } = core([{ name: 'Home', address: 'home.example' }]);
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    await screen.findByRole('complementary', { name: 'Home' });
    // Bookmarked: at the end of the game's list.
    addFavorite({ kind: 'listing', id: '7' }, 'Example Craft', 'play.example.com');
    await waitFor(() => {
      expect(list.map((one) => one.address)).toEqual(['home.example', 'play.example.com']);
    });
    await waitFor(() => {
      expect(favorites()[0]?.inGame).toBe(true);
    });
    expect(names()).toEqual(['Home', 'Example Craft']);
    // Taken out in the game: it leaves the favourites after the game.
    list.splice(1, 1);
    cleanup();
    render(<ServersView snapshot={snapshotFixture()} />);
    await waitFor(() => {
      expect(favorites()).toEqual([]);
    });
  });

  it('takes a bookmark’s server out of the game too', async () => {
    const { list } = core([{ name: 'Home', address: 'home.example' }]);
    addFavorite({ kind: 'listing', id: '7' }, 'Example Craft', 'play.example.com');
    render(<ServersView snapshot={snapshotFixture()} />);
    await waitFor(() => {
      expect(list).toHaveLength(2);
    });
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 2' }));
    fireEvent.click(await screen.findByRole('option', { name: /Example Craft/ }));
    const card = screen.getByRole('complementary', { name: 'Example Craft' });
    fireEvent.click(within(card).getByRole('button', { name: 'Remove from favourites' }));
    await waitFor(() => {
      expect(list.map((one) => one.address)).toEqual(['home.example']);
    });
  });

  it('keeps the game’s entry while another bookmark has the same address', async () => {
    const { list } = core([]);
    addFavorite({ kind: 'listing', id: '7' }, 'Example Craft', 'play.example.com');
    render(<ServersView snapshot={snapshotFixture()} />);
    await waitFor(() => {
      expect(favorites()[0]?.inGame).toBe(true);
    });
    // The same server's ad, bookmarked too.
    addFavorite({ kind: 'ad', id: '3' }, 'Example Craft', 'play.example.com');
    await waitFor(() => {
      expect(favorites().every((one) => one.inGame === true)).toBe(true);
    });
    removeFavorite({ kind: 'listing', id: '7' });
    expect(list.map((one) => one.address)).toEqual(['play.example.com']);
    expect(favorites().map((one) => one.server)).toEqual([{ kind: 'ad', id: '3' }]);
  });

  it('shows bookmarks only, with a way to the setting, while the list is not shared', async () => {
    const { list } = core([{ name: 'Home', address: 'home.example' }], false);
    addFavorite({ kind: 'listing', id: '7' }, 'Example Craft', 'play.example.com');
    const open = vi.fn();
    render(<ServersView snapshot={snapshotFixture()} onOpenGameSettings={open} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    expect(
      await screen.findByText(/Servers from the game aren’t shown/, { exact: false }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Game settings' }));
    expect(open).toHaveBeenCalledOnce();
    expect(names()).toEqual(['Example Craft']);
    // Nothing went to the game's list, and the bookmark waits to be linked.
    expect(list).toHaveLength(1);
    expect(favorites()[0]?.inGame).toBeUndefined();
  });

  it('keeps junk from the core out', async () => {
    mockIPC((cmd) => {
      if (cmd === 'feed_server_ads') return { ads: [], stale: false };
      if (cmd === 'game_servers')
        return {
          on: true,
          servers: [
            null,
            { name: 7, address: 'x.example' },
            { name: 'Long', address: 'a'.repeat(600) },
            { name: 'Bad picture', address: 'pic.example', icon: '"><script>' },
          ],
          full: false,
        };
      return null;
    });
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    await waitFor(() => {
      expect(names()).toEqual(['Bad picture']);
    });
    expect(screen.getAllByRole('option')[0]?.querySelector('img')).toBeNull();
  });

  it('shows what each game server says of itself, asked only for game servers', async () => {
    addFavorite({ kind: 'listing', id: '7' }, 'Example Craft', 'play.example.com');
    const { calls } = core(
      [
        { name: 'Home', address: 'home.example:25566' },
        { name: 'Example Craft', address: 'play.example.com' },
        { name: 'Down', address: 'down.example:25570' },
        { name: 'Srv', address: 'srv.example' },
        { name: 'Junk', address: 'junk.example' },
      ],
      true,
      {
        'home.example:25566': {
          state: 'up',
          version: '§cPaper 1.21.10',
          online: 3,
          max: 20,
          pingMs: 18,
          motd: '<img src=x onerror=alert(1)> Welcome home',
        },
        'down.example:25570': { state: 'down' },
        'junk.example': { state: 'up', online: -4, max: 'many', version: 7 },
      },
    );
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 5' }));
    const home = await screen.findByRole('option', { name: /Home/ });
    await waitFor(() => {
      expect(home).toHaveTextContent('Paper 1.21.10');
    });
    expect(home).toHaveTextContent('3');
    const card = screen.getByRole('complementary', { name: 'Home' });
    expect(within(card).getByText('3 of 20 online')).toBeVisible();
    expect(within(card).getByText('18 ms')).toBeVisible();
    expect(within(card).getByText('<img src=x onerror=alert(1)> Welcome home')).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();
    expect(await screen.findByRole('option', { name: /Down/ })).toHaveTextContent('Offline');
    fireEvent.click(screen.getByRole('option', { name: /Srv/ }));
    const srv = screen.getByRole('complementary', { name: 'Srv' });
    expect(within(srv).getByText(/No response on port 25565/)).toBeVisible();
    fireEvent.click(screen.getByRole('option', { name: /Junk/ }));
    const junk = screen.getByRole('complementary', { name: 'Junk' });
    expect(within(junk).queryByText(/-4|many/)).toBeNull();
    // The catalog's server is not asked: the catalog says it.
    const asked = calls
      .filter((one) => one.cmd === 'game_server_status')
      .map((one) => one.args.address);
    expect(asked).not.toContain('play.example.com');
    expect(new Set(asked).size).toBe(asked.length);
  });

  it('adds a server by its address, refusing what is not one', async () => {
    const { calls, list } = core([{ name: 'Home', address: 'home.example' }]);
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Add by address' }));
    const form = await screen.findByRole('complementary', { name: 'Server by address' });
    const address = within(form).getByRole('textbox', { name: 'Address' });
    for (const junk of ['play example com', '-Dx=1', 'a@b@c', 'x'.repeat(600)]) {
      fireEvent.change(address, { target: { value: junk } });
      fireEvent.click(within(form).getByRole('button', { name: 'Add' }));
      expect(await within(form).findByRole('alert')).toHaveTextContent(/not a server address/);
    }
    expect(calls.some((one) => one.cmd === 'edit_game_servers')).toBe(false);
    fireEvent.change(address, { target: { value: ' friends.example.net:25570 ' } });
    fireEvent.change(within(form).getByRole('textbox', { name: 'Name' }), {
      target: { value: 'Friends' },
    });
    fireEvent.click(within(form).getByRole('button', { name: 'Add' }));
    await screen.findByRole('complementary', { name: 'Friends' });
    expect(list.map((one) => one.address)).toEqual(['home.example', 'friends.example.net:25570']);
    expect(names()).toEqual(['Home', 'Friends']);
  });

  it('renames a game server in its card', async () => {
    const { list } = core([{ name: 'Home', address: 'home.example' }]);
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 1' }));
    const card = await screen.findByRole('complementary', { name: 'Home' });
    fireEvent.click(within(card).getByRole('button', { name: 'Rename' }));
    const input = within(card).getByRole('textbox', { name: 'Server name' });
    expect(input).toHaveAttribute('maxLength', '64');
    // Escape leaves the name as it was.
    fireEvent.change(input, { target: { value: 'Nope' } });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(within(card).queryByRole('textbox')).toBeNull();
    fireEvent.click(within(card).getByRole('button', { name: 'Rename' }));
    fireEvent.change(within(card).getByRole('textbox', { name: 'Server name' }), {
      target: { value: 'Дом' },
    });
    fireEvent.click(within(card).getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(names()).toEqual(['Дом']);
    });
    expect(list[0]?.name).toBe('Дом');
  });

  it('moves a game server with Alt and the arrows, not while searching', async () => {
    const { calls, list } = core([
      { name: 'A', address: 'a.example' },
      { name: 'B', address: 'b.example' },
      { name: 'C', address: 'c.example' },
    ]);
    render(<ServersView snapshot={snapshotFixture()} />);
    fireEvent.click(await screen.findByRole('radio', { name: 'Favourites 3' }));
    await screen.findByRole('listbox', { name: 'Favourite servers' });
    await waitFor(() => {
      expect(names()).toEqual(['A', 'B', 'C']);
    });
    expect(screen.getByText(/Drag to reorder/)).toBeVisible();
    const listbox = screen.getByRole('listbox', { name: 'Favourite servers' });
    fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    fireEvent.keyDown(listbox, { key: 'ArrowDown', altKey: true });
    await waitFor(() => {
      expect(names()).toEqual(['A', 'C', 'B']);
    });
    expect(list.map((one) => one.name)).toEqual(['A', 'C', 'B']);
    // Up from the top goes nowhere.
    fireEvent.keyDown(listbox, { key: 'Home' });
    fireEvent.keyDown(listbox, { key: 'ArrowUp', altKey: true });
    const moves = () =>
      calls.filter(
        (one) =>
          one.cmd === 'edit_game_servers' &&
          'move' in (one.args.request as { payload: object }).payload,
      ).length;
    expect(moves()).toBe(1);
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'c' } });
    await waitFor(() => {
      expect(screen.queryByText(/Drag to reorder/)).toBeNull();
    });
    fireEvent.keyDown(screen.getByRole('listbox', { name: 'Favourite servers' }), {
      key: 'ArrowDown',
      altKey: true,
    });
    expect(moves()).toBe(1);
  });
});
