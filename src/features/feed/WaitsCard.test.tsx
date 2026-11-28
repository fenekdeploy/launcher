import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { FavReady } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { WaitsCard } from './WaitsCard';

const vanilla = instanceFixture({ id: '00000000-0000-4000-8000-000000000001', versionId: '26.3' });
const fabric = instanceFixture({
  id: '00000000-0000-4000-8000-000000000002',
  versionId: '26.3',
  loader: { kind: 'fabric', version: '0.17.3' },
});

function ready(n: number, title = `Mod ${String(n)}`): FavReady {
  return {
    project: `00000000-0000-4000-8000-00000000010${String(n)}`,
    game: '26.3',
    loader: 'fabric',
    versionId: `00000000-0000-4000-8000-00000000020${String(n)}`,
    number: `1.${String(n)}`,
    title,
    kind: 'mod',
    icon: null,
  };
}

describe('WaitsCard', () => {
  afterEach(cleanup);

  it('names what came out and opens it with an installation it fits', () => {
    const onOpen = vi.fn();
    render(
      <WaitsCard
        ready={[ready(1, '<b>Lithium</b>'), ready(2), ready(3), ready(4), ready(5)]}
        instances={[vanilla, fabric]}
        selected={vanilla.id}
        onOpen={onOpen}
        onHide={vi.fn()}
      />,
    );
    expect(
      screen.getByRole('heading', { name: '5 versions you’ve been waiting for are out' }),
    ).toBeVisible();
    // The owner's text stays text.
    expect(screen.getByText('<b>Lithium</b>')).toBeVisible();
    expect(screen.getAllByText('26.3 Fabric')).toHaveLength(3);
    expect(screen.getByText(/^and 2 more/i)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open in favourites' }));
    // The chosen installation is vanilla: the one it fits is opened instead.
    expect(onOpen).toHaveBeenCalledWith(fabric.id);
  });

  it('shows nothing when nothing came out', () => {
    const { container } = render(
      <WaitsCard ready={[]} instances={[]} selected={null} onOpen={vi.fn()} onHide={vi.fn()} />,
    );
    expect(container).toBeEmptyDOMElement();
  });
});
