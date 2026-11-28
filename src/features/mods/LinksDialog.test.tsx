import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { ModLink, ModsLinks } from '../../lib/contracts';
import { instanceFixture } from '../../test/fixtures';
import { LinksDialog } from './LinksDialog';

const link = (
  name: string,
  state: ModLink['state'] = 'on',
  extra: Partial<ModLink> = {},
): ModLink => ({
  path: state === 'missing' ? null : `mods/${name}.jar${state === 'off' ? '.disabled' : ''}`,
  modId: name.toLowerCase(),
  name,
  state,
  wanted: null,
  have: null,
  ...extra,
});

const create: ModsLinks = {
  read: true,
  modIds: ['create'],
  needs: [
    link('Ponder', 'missing'),
    link('Sodium', 'wrong', { wanted: '>=0.6.13', have: '0.6.11' }),
    link('Flywheel'),
  ],
  neededBy: [link('Rails', 'off'), link('Crafts')],
};
const flywheel: ModsLinks = {
  read: true,
  modIds: ['flywheel'],
  needs: [link('FabricApi')],
  neededBy: [link('Create')],
};

function setup(answers: Record<string, ModsLinks>) {
  const calls: { cmd: string; args: Record<string, unknown> }[] = [];
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: a });
    if (cmd === 'mods_links') return answers[a['path'] as string] ?? null;
    if (cmd === 'mods_fix') return null;
    return null;
  });
  const onChanged = vi.fn();
  render(
    <LinksDialog
      instance={instanceFixture({ id: 'i-1' })}
      start={{ path: 'mods/Create.jar', title: 'Create' }}
      look={(path) =>
        path === 'mods/Flywheel.jar' ? { title: 'Flywheel (catalog)', icon: null } : null
      }
      waiting={false}
      onChanged={onChanged}
      onClose={vi.fn()}
    />,
  );
  return { calls, onChanged };
}

describe('LinksDialog', () => {
  it('shows both sides with how each neighbour stands', async () => {
    const { calls } = setup({ 'mods/Create.jar': create });
    await screen.findByText('Flywheel (catalog)');
    expect(screen.getByRole('heading', { name: 'It needs' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Needed by' })).toBeInTheDocument();
    expect(screen.getByText('Not in the installation')).toBeInTheDocument();
    expect(
      screen.getByText(/Needs .*>=0\.6\.13.*, but .*0\.6\.11.* is installed/),
    ).toBeInTheDocument();
    expect(screen.getByText('Turned off')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Turn on' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Add' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Update' })).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'mods_links')?.args).toEqual({
      instanceId: 'i-1',
      path: 'mods/Create.jar',
    });
    expect(calls.some((c) => c.cmd === 'stats_links' && c.args['step'] === 'open')).toBe(true);
  });

  it('walks to a neighbour and back along the path', async () => {
    const { calls } = setup({ 'mods/Create.jar': create, 'mods/Flywheel.jar': flywheel });
    fireEvent.click(await screen.findByRole('button', { name: /Flywheel \(catalog\)/ }));
    await screen.findByText('FabricApi');
    const path = screen.getByRole('navigation', { name: 'Link path' });
    expect(within(path).getByText('Flywheel (catalog)')).toHaveAttribute('aria-current', 'page');
    expect(calls.some((c) => c.cmd === 'stats_links' && c.args['step'] === 'step')).toBe(true);
    fireEvent.click(within(path).getByRole('button', { name: 'Create' }));
    await screen.findByText('Rails');
    expect(screen.queryByRole('navigation', { name: 'Link path' })).toBeNull();
  });

  it('turns a neighbour on and asks the catalog for a missing one', async () => {
    const { calls, onChanged } = setup({ 'mods/Create.jar': create });
    fireEvent.click(await screen.findByRole('button', { name: 'Turn on' }));
    await waitFor(() => {
      expect(onChanged).toHaveBeenCalled();
    });
    const turned = calls.find((c) => c.cmd === 'mods_set_enabled');
    expect(JSON.stringify(turned?.args)).toContain('"path":"mods/Rails.jar.disabled"');
    expect(JSON.stringify(turned?.args)).toContain('"enabled":true');
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await screen.findByText('There’s no matching version in the catalog.');
    expect(calls.find((c) => c.cmd === 'mods_fix')?.args).toEqual({
      instanceId: 'i-1',
      modId: 'ponder',
    });
  });

  it('shows seven and "and N more" past eight, then a list with a search', async () => {
    const many: ModsLinks = {
      read: true,
      modIds: ['fabric-api'],
      needs: [],
      neededBy: Array.from({ length: 110 }, (_, i) => link(`Mod${String(i).padStart(3, '0')}`)),
    };
    setup({ 'mods/Create.jar': many });
    await screen.findByText('Mod000');
    expect(screen.getByText('Mod006')).toBeInTheDocument();
    expect(screen.queryByText('Mod007')).toBeNull();
    expect(screen.getByText('Nothing except the game and the loader')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'and 103 more' }));
    expect(screen.getByText('Mod109')).toBeInTheDocument();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search these' }), {
      target: { value: 'mod10' },
    });
    expect(screen.queryByText('Mod000')).toBeNull();
    expect(screen.getByText('Mod100')).toBeInTheDocument();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search these' }), {
      target: { value: 'zzz' },
    });
    expect(screen.getByText('Nothing found.')).toBeInTheDocument();
  });

  it('keeps a name from a jar as text', async () => {
    setup({
      'mods/Create.jar': {
        read: false,
        modIds: [],
        needs: [],
        neededBy: [link('<img src=x onerror=alert(1)>')],
      },
    });
    expect(await screen.findByText('<img src=x onerror=alert(1)>')).toBeInTheDocument();
    expect(document.querySelector('img[src="x"]')).toBeNull();
    expect(
      screen.getByText('Couldn’t read the file, so we don’t know what it needs.'),
    ).toBeInTheDocument();
  });
});
