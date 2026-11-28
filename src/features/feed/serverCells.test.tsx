import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ServerAd } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { TILE_SIZE, useServersTile } from './serverCells';
import { forgetServerAds } from './useServerAds';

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

function backend(ads: ServerAd[] | 'fail'): Calls {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: (args ?? {}) as Record<string, unknown> });
    if (cmd === 'feed_server_ads') {
      if (ads === 'fail') throw new Error('offline');
      return { ads, stale: false };
    }
    return null;
  });
  return calls;
}

function Harness({ onOpenServers }: { onOpenServers: (id: string | null) => void }) {
  return <div role="list">{useServersTile(snapshotFixture(), 0, { onOpenServers })}</div>;
}

function show() {
  const onOpenServers = vi.fn();
  render(<Harness onOpenServers={onOpenServers} />);
  return onOpenServers;
}

const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });

describe('the servers tile in the feed', () => {
  afterEach(() => {
    cleanup();
    forgetServerAds();
    window.localStorage.clear();
  });

  it('repeats the first servers of the Servers tab, in its order', async () => {
    const calls = backend(Array.from({ length: 12 }, (_, i) => ad(String(i + 1))));
    const onOpenServers = show();
    const tile = await screen.findByRole('article', { name: 'Servers' });
    expect(calls.find((c) => c.cmd === 'feed_server_ads')?.args).toEqual({
      place: 'servers',
      refresh: false,
    });
    expect(within(tile).getByText('Ad')).toBeVisible();
    const rows = within(
      within(tile).getByRole('list', { name: 'Advertised servers' }),
    ).getAllByRole('listitem');
    expect(rows).toHaveLength(TILE_SIZE);
    expect(rows.map((row) => row.querySelector('bdi')?.textContent)).toEqual(
      Array.from({ length: TILE_SIZE }, (_, i) => `Server ${String(i + 1)}`),
    );
    // The first place: its text and Play; the first three are marked.
    const first = rows[0] as HTMLElement;
    expect(within(first).getByText('About server 1.')).toBeVisible();
    expect(within(first).getByRole('button', { name: /^Play/ })).toBeEnabled();
    expect(within(first).getByText(', 1st place', { exact: false })).toBeInTheDocument();
    expect(
      within(rows[2] as HTMLElement).getByText(', 3rd place', { exact: false }),
    ).toBeInTheDocument();
    expect(within(rows[3] as HTMLElement).queryByText(/place/)).toBeNull();
    expect(within(rows[3] as HTMLElement).queryByRole('button', { name: /^Play/ })).toBeNull();
    // A row opens its server on the tab; More servers… the tab itself.
    fireEvent.click(within(rows[4] as HTMLElement).getByRole('button', { name: 'Server 5' }));
    expect(onOpenServers).toHaveBeenLastCalledWith('5');
    fireEvent.click(within(tile).getByRole('button', { name: 'More servers…' }));
    expect(onOpenServers).toHaveBeenLastCalledWith(null);
  });

  it('shows a server that does not answer as offline', async () => {
    backend([ad('1'), ad('2', { up: false })]);
    show();
    const tile = await screen.findByRole('article', { name: 'Servers' });
    expect(within(tile).getAllByRole('listitem')).toHaveLength(2);
    expect(within(tile).getByText('Offline')).toBeInTheDocument();
  });

  it('shows nothing without servers or when the service cannot be reached', async () => {
    backend([]);
    const first = render(<Harness onOpenServers={vi.fn()} />);
    await settle();
    expect(screen.queryByRole('article')).toBeNull();
    first.unmount();
    forgetServerAds();
    backend('fail');
    render(<Harness onOpenServers={vi.fn()} />);
    await settle();
    expect(screen.queryByRole('article')).toBeNull();
  });
});
