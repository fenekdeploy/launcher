import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it } from 'vitest';
import type { GameServer } from '../../lib/contracts';
import { instanceFixture, snapshotFixture } from '../../test/fixtures';
import { InstanceServersCard } from './InstanceServersCard';

type Calls = { cmd: string; args: Record<string, unknown> }[];

/** A core with an installation's own list, changed as the real one does. */
function core(servers: GameServer[], own = true, running = false) {
  const calls: Calls = [];
  const list = [...servers];
  const view = () => ({
    own,
    running,
    servers: own ? list.map((one) => ({ ...one })) : [],
    full: false,
  });
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    if (cmd === 'instance_servers') return view();
    if (cmd === 'edit_instance_servers') {
      const payload = (given.request as { payload: { change: Record<string, unknown> } }).payload;
      const change = payload.change;
      const row = change.row as number | undefined;
      const at = (address: string) =>
        row !== undefined && list[row]?.address.toLowerCase() === address.toLowerCase()
          ? row
          : list.findIndex((one) => one.address.toLowerCase() === address.toLowerCase());
      const add = change.add as { name: string; address: string } | undefined;
      const rename = change.rename as { name: string; address: string } | undefined;
      const move = change.move as { to: number; address: string } | undefined;
      if (add !== undefined) list.push({ name: add.name, address: add.address });
      else if (rename !== undefined) {
        const one = list[at(rename.address)];
        if (one !== undefined) one.name = rename.name;
      } else if (move !== undefined) {
        const [one] = list.splice(at(move.address), 1);
        if (one !== undefined) list.splice(move.to, 0, one);
      } else list.splice(at(String(change.remove)), 1);
      return view();
    }
    if (cmd === 'game_server_status') return { state: 'down' };
    return null;
  });
  return { calls, list };
}

const own = instanceFixture({
  id: '33333333-3333-4333-8333-333333333333',
  displayName: 'Own settings',
  health: 'ready',
  ownGameSettings: true,
});

function names(): string[] {
  return within(screen.getByRole('list', { name: 'This installation’s servers' }))
    .getAllByRole('listitem')
    .map((one) => one.querySelector('bdi')?.textContent ?? '');
}

afterEach(() => {
  cleanup();
});

describe('An installation’s own servers (stage 5)', () => {
  it('shows nothing for an installation with the shared list', async () => {
    const { calls } = core([], false);
    render(<InstanceServersCard instance={own} snapshot={snapshotFixture()} />);
    await waitFor(() => {
      expect(calls.some((one) => one.cmd === 'instance_servers')).toBe(true);
    });
    expect(screen.queryByRole('region', { name: 'Servers' })).toBeNull();
  });

  it('renames, removes, moves and adds in the installation’s own list', async () => {
    const { calls, list } = core([
      { name: '§cClass', address: 'class.example.org' },
      { name: 'Brother', address: 'hc.example.net:25570' },
    ]);
    render(<InstanceServersCard instance={own} snapshot={snapshotFixture()} />);
    await screen.findByRole('region', { name: 'Servers' });
    expect(names()).toEqual(['Class', 'Brother']);
    // Statuses are asked for this installation's list.
    await waitFor(() => {
      expect(calls.find((one) => one.cmd === 'game_server_status')?.args).toMatchObject({
        address: 'class.example.org',
        instanceId: own.id,
      });
    });
    fireEvent.keyDown(screen.getByRole('button', { name: 'Rename: Brother' }), {
      key: 'ArrowUp',
      altKey: true,
    });
    await waitFor(() => {
      expect(names()).toEqual(['Brother', 'Class']);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Rename: Class' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Server name' }), {
      target: { value: 'Класс' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => {
      expect(names()).toEqual(['Brother', 'Класс']);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Remove: Brother' }));
    await waitFor(() => {
      expect(names()).toEqual(['Класс']);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add by address' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Address' }), {
      target: { value: 'not an address' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/not a server address/);
    fireEvent.change(screen.getByRole('textbox', { name: 'Address' }), {
      target: { value: 'new.example' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(names()).toEqual(['Класс', 'Minecraft Server']);
    });
    expect(list.map((one) => one.address)).toEqual(['class.example.org', 'new.example']);
    // Every change names the installation.
    for (const one of calls.filter((c) => c.cmd === 'edit_instance_servers'))
      expect(one.args).toMatchObject({ request: { payload: { instanceId: own.id } } });
  });

  it('changes the row picked when one address is there twice', async () => {
    core([
      { name: 'Home', address: 'home.example' },
      { name: 'Home again', address: 'home.example' },
    ]);
    render(<InstanceServersCard instance={own} snapshot={snapshotFixture()} />);
    await screen.findByRole('region', { name: 'Servers' });
    expect(names()).toEqual(['Home', 'Home again']);
    fireEvent.click(screen.getByRole('button', { name: 'Remove: Home again' }));
    await waitFor(() => {
      expect(names()).toEqual(['Home']);
    });
  });

  it('changes nothing while the installation’s game runs', async () => {
    const { calls } = core([{ name: 'Class', address: 'class.example.org' }], true, true);
    render(<InstanceServersCard instance={own} snapshot={snapshotFixture()} />);
    await screen.findByText(/while the game is running,/);
    expect(screen.getByRole('button', { name: 'Add by address' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Rename: Class' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Remove: Class' })).toBeDisabled();
    expect(calls.some((one) => one.cmd === 'edit_instance_servers')).toBe(false);
  });
});
