import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { RouteView } from '../../lib/contracts';
import { snapshotFixture } from '../../test/fixtures';
import { ServerRouteSettings } from './ServerRouteSettings';

const edges = [
  { id: 'eu', label: 'europe' },
  { id: 'cn', label: 'asia' },
];

function show(route: RouteView, serverRoute = 'automatic') {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  const settings = { ...snapshotFixture().settings, serverRoute };
  render(<ServerRouteSettings settings={settings} route={route} />);
  return calls;
}

describe('ServerRouteSettings', () => {
  it('offers the edges of the list by name and picks one', async () => {
    const calls = show({ current: 'cn', why: 'cloudflare_failed', edges });
    expect(screen.getByRole('radio', { name: /Automatic/ })).toBeChecked();
    expect(screen.getByRole('radio', { name: /Cloudflare/ })).not.toBeChecked();
    expect(screen.getByRole('radio', { name: /Europe/ })).toBeVisible();
    expect(
      screen.getByText('Now: Asia, because Cloudflare didn’t respond to the check.'),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: /Asia/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { serverRoute: 'cn' } },
      });
    });
  });

  it('shows only Automatic and Cloudflare without edges', () => {
    show({ current: null, why: 'no_edges', edges: [] });
    expect(screen.getAllByRole('radio')).toHaveLength(2);
    expect(screen.getByText('Now: Cloudflare. There are no other routes yet.')).toBeVisible();
  });

  it('names an edge whose label it does not know by its id, as text', () => {
    show({
      current: 'zz',
      why: 'edge_faster',
      edges: [{ id: 'zz', label: 'mars' }],
    });
    expect(screen.getByRole('radio', { name: /Server zz/ })).toBeVisible();
    expect(
      screen.getByText('Now: Server zz, since it’s at least twice as fast as Cloudflare here.'),
    ).toBeVisible();
    // A label is a catalog key, never a path into the catalog's other entries.
    show({ current: null, why: 'kept', edges: [{ id: 'yy', label: 'constructor' }] });
    expect(screen.getByRole('radio', { name: /Server yy/ })).toBeVisible();
  });

  it('warns when the picked edge is gone from the list', () => {
    show({ current: null, why: 'picked_unlisted', edges: [] }, 'eu');
    expect(screen.getByRole('status')).toHaveTextContent(
      'The server you chose isn’t available right now, so the launcher is picking the route itself. Now: Cloudflare.',
    );
    for (const radio of screen.getAllByRole('radio')) expect(radio).not.toBeChecked();
  });
});
