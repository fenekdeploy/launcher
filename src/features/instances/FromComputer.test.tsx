import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { BackAsk, HomeEvent, HomeState, TakeOffer } from '../../lib/contracts';
import { isolate } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { HomeLine, UpdateFromComputer, WorldFromPhone, WorldToComputer } from './FromComputer';
import { TakeFromComputer } from './TakeFromComputer';
import { ToPhone } from './ToPhone';
import { useHomeState } from './useHomeState';

type Call = { cmd: string; args: unknown };
const MIB = 1024 * 1024;
const GIB = 1024 * MIB;

function backend(answer: (cmd: string, args: unknown) => unknown) {
  const calls: Call[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      return answer(cmd, args);
    },
    { shouldMockEvents: true },
  );
  return calls;
}

const notFound = {
  code: 'NETWORK_ERROR',
  message: 'Couldn’t find the computer. Open the launcher on it while it’s on the same Wi-Fi.',
  safeDetails: { transferProblem: 'not_found' },
};

describe('the computer remembers phones', () => {
  it('names the phone in the code window and forgets it', async () => {
    let phones = [{ id: 'p1', phone: 'Poco X8 Pro' }];
    const calls = backend((cmd) => {
      if (cmd === 'transfer_give_start')
        return {
          qr: { size: 41, path: 'M4 4h7v1h-7z' },
          expiresAt: new Date(Date.now() + 300_000).toISOString(),
        };
      if (cmd === 'transfer_phones') return phones;
      if (cmd === 'transfer_forget') phones = [];
      return null;
    });
    render(<ToPhone instance={instanceFixture()} onClose={vi.fn()} />);
    expect(
      await screen.findByText(
        `This computer remembers the phone “${isolate('Poco X8 Pro')}”, so it can get changes and worlds without a code.`,
      ),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Forget' }));
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Forget' })).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'transfer_forget')?.args).toEqual({ phone: 'p1' });
  });

  it('asks before it takes a world from a phone', async () => {
    const calls = backend(() => null);
    render(<WorldFromPhone />);
    expect(screen.queryByRole('dialog')).toBeNull();
    const ask: BackAsk = {
      instanceId: 'i1',
      phone: 'Poco X8 Pro',
      world: 'Island',
      name: 'With mods',
      bytes: 140 * MIB,
    };
    await act(() => emit('transfer://back-ask', ask));
    const dialog = screen.getByRole('dialog', { name: 'Get the world from your phone?' });
    expect(within(dialog).getByText(/”\. The world on this computer/)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Get world' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'transfer_back_answer')?.args).toEqual({ give: true });
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

const relayOffer: TakeOffer = {
  name: 'With mods',
  computer: 'DESKTOP-AI',
  game: '1.21.1',
  loader: { kind: 'fabric', version: '0.17.2' },
  mods: 186,
  bytes: 2 * GIB,
  worlds: [
    { folder: 'Island', bytes: 2.4 * GIB },
    { folder: 'Build', bytes: 300 * MIB },
  ],
  lastWorld: 'Island',
  heldBytes: 0,
  freeBytes: 40 * GIB,
  unchecked: 0,
  pcOnly: [],
  relay: true,
  relayLimit: GIB,
};

describe('taking over the relay', () => {
  it('says a big world comes at home and what is left to come', async () => {
    const made = instanceFixture({ id: 'new', displayName: 'With mods' });
    backend((cmd) =>
      cmd === 'transfer_take_open' ? relayOffer : cmd === 'transfer_take' ? made : null,
    );
    render(<TakeFromComputer link="x" onPlay={vi.fn()} onClose={vi.fn()} />);
    const dialog = screen.getByRole('dialog', { name: 'Get from computer' });
    expect(await within(dialog).findByText(/on a different network/)).toBeVisible();
    expect(
      within(dialog).getByText('2.4 GiB · over 1.0 GiB, will transfer over Wi‑Fi at home'),
    ).toBeVisible();
    // A world that fits in the relay's share comes now.
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Build' }));
    expect(within(dialog).getByText('300.0 MiB')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Take' }));
    expect(
      await within(dialog).findByText(
        `The world “${isolate('Island')}” will arrive at home once your phone and computer are on the same Wi‑Fi network with the launcher open on both.`,
      ),
    ).toBeVisible();
  });
});

const home = (state: Partial<HomeState>): HomeState => ({
  computer: 'DESKTOP-AI',
  waiting: [],
  now: null,
  ...state,
});

function Line({ id }: { id: string }) {
  const { home: state, refresh } = useHomeState(id);
  return state === null ? null : <HomeLine instanceId={id} home={state} onChanged={refresh} />;
}

describe('the line under the head', () => {
  it('shows a waiting world, stops waiting, and shows a world coming', async () => {
    let state = home({ waiting: [{ folder: 'Island', bytes: 2.4 * GIB }] });
    const calls = backend((cmd) => {
      if (cmd === 'transfer_home_state') return state;
      if (cmd === 'transfer_stop_waiting') state = home({});
      return null;
    });
    render(<Line id="i1" />);
    expect(
      await screen.findByText(
        `“${isolate('Island')}” will download when you’re home on Wi‑Fi (2.4 GiB)`,
      ),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Don’t wait' }));
    await waitFor(() => {
      expect(screen.queryByText(/” will arrive/)).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'transfer_stop_waiting')?.args).toEqual({
      instanceId: 'i1',
    });

    const coming: HomeEvent = {
      instanceId: 'i1',
      role: 'giving',
      device: 'Poco X8 Pro',
      world: null,
      phase: 'running',
      bytes: 12 * MIB,
      totalBytes: 38 * MIB,
    };
    await act(() => emit('transfer://home', { ...coming, instanceId: 'other' }));
    expect(screen.queryByRole('status')).toBeNull();
    await act(() => emit('transfer://home', coming));
    expect(screen.getByRole('status')).toHaveTextContent(
      `The phone “${isolate('Poco X8 Pro')}” is getting changes: 12.0 MiB of 38.0 MiB`,
    );
    await act(() => emit('transfer://home', { ...coming, phase: 'done' }));
    await waitFor(() => {
      expect(screen.queryByRole('status')).toBeNull();
    });
  });
});

describe('Update from the computer', () => {
  it('says what changed and takes only that', async () => {
    const instance = instanceFixture({ id: 'i1', displayName: 'With mods' });
    const calls = backend((cmd) =>
      cmd === 'transfer_update_open'
        ? {
            computer: 'DESKTOP-AI',
            mods: 4,
            configs: 12,
            others: 0,
            bytes: 38 * MIB,
            nothing: false,
          }
        : cmd === 'transfer_update'
          ? instance
          : null,
    );
    render(<UpdateFromComputer instance={instance} computer="DESKTOP-AI" onClose={vi.fn()} />);
    const dialog = screen.getByRole('dialog', { name: 'Update from the computer' });
    expect(
      await within(dialog).findByText(
        `Changes from “${isolate('DESKTOP-AI')}”: 4 mods, 12 configs, 38.0 MiB.`,
      ),
    ).toBeVisible();
    expect(within(dialog).getByText('Worlds on your phone won’t be changed.')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Update' }));
    expect(
      await within(dialog).findByText(`“${isolate('With mods')}” was updated from the computer.`),
    ).toBeVisible();
    expect(calls.find((c) => c.cmd === 'transfer_update_open')?.args).toEqual({
      instanceId: 'i1',
    });
    expect(calls.some((c) => c.cmd === 'transfer_update')).toBe(true);
  });

  it('names the computer it did not find', async () => {
    backend((cmd) => {
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- mirrors the IPC error envelope
      return cmd === 'transfer_update_open' ? Promise.reject(notFound) : null;
    });
    render(
      <UpdateFromComputer instance={instanceFixture()} computer="DESKTOP-AI" onClose={vi.fn()} />,
    );
    expect(
      await screen.findByText(
        `Can’t find “${isolate('DESKTOP-AI')}”. Open the launcher on it and make sure it’s on the same Wi‑Fi network.`,
      ),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Update' })).toBeNull();
  });
});

describe('Give a world to the computer', () => {
  it('gives the chosen world and says where it went', async () => {
    const calls = backend((cmd) =>
      cmd === 'transfer_back_worlds'
        ? [
            { folder: 'Old', bytes: 80 * MIB, changed: Date.now() - 5 * 86_400_000 },
            { folder: 'Island', bytes: 1.2 * GIB, changed: Date.now() },
          ]
        : null,
    );
    render(
      <WorldToComputer
        instance={instanceFixture({ id: 'i1' })}
        computer="DESKTOP-AI"
        onClose={vi.fn()}
      />,
    );
    const dialog = screen.getByRole('dialog', { name: 'Send world to computer' });
    // The world played last is chosen.
    expect(await within(dialog).findByRole('radio', { name: 'Island' })).toBeChecked();
    expect(within(dialog).getByText('changed today · 1.2 GiB')).toBeVisible();
    expect(within(dialog).getByText(/” will ask first, and it’ll save/)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Send' }));
    expect(
      await within(dialog).findByText(
        `“${isolate('Island')}” is now on “${isolate('DESKTOP-AI')}”.`,
      ),
    ).toBeVisible();
    expect(calls.find((c) => c.cmd === 'transfer_give_back')?.args).toEqual({
      instanceId: 'i1',
      world: 'Island',
    });
  });
});
