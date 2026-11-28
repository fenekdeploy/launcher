import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it, vi } from 'vitest';
import type { GiveEvent, InstanceSummary, TakeOffer } from '../../lib/contracts';
import { isolate } from '../../lib/strings';
import { instanceFixture } from '../../test/fixtures';
import { TakeFromComputer } from './TakeFromComputer';
import { ToPhone } from './ToPhone';

type Call = { cmd: string; args: unknown };
const MIB = 1024 * 1024;

function backend(answer: (cmd: string) => unknown) {
  const calls: Call[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      return answer(cmd);
    },
    { shouldMockEvents: true },
  );
  return calls;
}

const code = {
  qr: { size: 41, path: 'M4 4h7v1h-7z' },
  expiresAt: new Date(Date.now() + 5 * 60 * 1000).toISOString(),
};

const give = (event: Partial<GiveEvent>) =>
  act(() =>
    emit('transfer://give', { phone: null, bytes: 0, totalBytes: 0, ...event } as GiveEvent),
  );

describe('ToPhone', () => {
  it('shows the code, asks before it gives, and ends the code when closed', async () => {
    const calls = backend((cmd) => (cmd === 'transfer_give_start' ? code : null));
    const onClose = vi.fn();
    const instance = instanceFixture({ displayName: 'With mods' });
    render(<ToPhone instance={instance} onClose={onClose} />);
    const dialog = screen.getByRole('dialog', { name: `Send to phone: “${isolate('With mods')}”` });
    expect(
      await within(dialog).findByRole('img', { name: 'Scan with your phone’s camera' }),
    ).toBeVisible();
    expect(within(dialog).getByText(/same Wi-Fi/)).toBeVisible();
    expect(within(dialog).getByRole('timer')).toHaveTextContent(/Code expires in [45]:\d\d/);
    expect(calls.find((c) => c.cmd === 'transfer_give_start')?.args).toEqual({
      instanceId: instance.id,
    });

    await give({ phase: 'asking', phone: 'Poco X8 Pro' });
    const ask = screen.getByRole('dialog', { name: 'Send to phone?' });
    expect(
      within(ask).getByText(
        `The phone “${isolate('Poco X8 Pro')}” wants to get “${isolate('With mods')}”.`,
      ),
    ).toBeVisible();
    fireEvent.click(within(ask).getByRole('button', { name: 'Send' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'transfer_give_answer')?.args).toEqual({ give: true });
    });
    await give({ phase: 'sending', bytes: 10 * MIB, totalBytes: 40 * MIB });
    expect(screen.getByText(/Sending to phone: 10\.0 MiB of 40\.0 MiB/)).toBeVisible();
    await give({ phase: 'done' });
    expect(screen.getByText(`“${isolate('With mods')}” is now on the phone.`)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(onClose).toHaveBeenCalled();
    expect(calls.some((c) => c.cmd === 'transfer_give_stop')).toBe(true);
  });

  it('offers a new code when the phone went away', async () => {
    const calls = backend((cmd) => (cmd === 'transfer_give_start' ? code : null));
    render(<ToPhone instance={instanceFixture()} onClose={vi.fn()} />);
    await screen.findByRole('img');
    await give({ phase: 'dropped' });
    expect(screen.getByText(/Your phone disconnected\./)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'New code' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'transfer_give_start')).toHaveLength(2);
    });
    expect(await screen.findByRole('img')).toBeVisible();
  });
});

const offer: TakeOffer = {
  name: 'With mods',
  computer: 'DESKTOP-AI',
  game: '1.21.1',
  loader: { kind: 'fabric', version: '0.16.14' },
  mods: 186,
  bytes: 2000 * MIB,
  worlds: [
    { folder: 'Island', bytes: 1100 * MIB },
    { folder: 'Creative', bytes: 240 * MIB },
  ],
  lastWorld: 'Island',
  heldBytes: 0,
  freeBytes: 41 * 1024 * MIB,
  unchecked: 12,
  pcOnly: [],
  relay: false,
  relayLimit: 1024 * MIB,
};

describe('TakeFromComputer', () => {
  it('shows what comes, takes the ticked worlds and offers Play', async () => {
    const made: InstanceSummary = instanceFixture({ id: 'new', displayName: 'With mods' });
    const calls = backend((cmd) =>
      cmd === 'transfer_take_open' ? offer : cmd === 'transfer_take' ? made : null,
    );
    const onPlay = vi.fn();
    render(<TakeFromComputer link="key.192.168.1.2:1.secret" onPlay={onPlay} onClose={vi.fn()} />);
    const dialog = screen.getByRole('dialog', { name: 'Get from computer' });
    expect(within(dialog).getByText('Confirm on your computer.')).toBeVisible();
    expect(await within(dialog).findByText('With mods')).toBeVisible();
    expect(within(dialog).getByText('186 mods')).toBeVisible();
    expect(within(dialog).getByText('3.3 GiB')).toBeVisible();
    expect(within(dialog).getByText(`From computer “${isolate('DESKTOP-AI')}”`)).toBeVisible();
    expect(within(dialog).getByText('12 mods haven’t been tested on phones')).toBeVisible();
    expect(within(dialog).getByRole('checkbox', { name: 'Island' })).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: 'Creative' })).not.toBeChecked();
    fireEvent.click(within(dialog).getByRole('checkbox', { name: 'Creative' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Take' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'transfer_take')?.args).toEqual({
        worlds: ['Island', 'Creative'],
      });
    });
    expect(await within(dialog).findByText(`“${isolate('With mods')}” is ready.`)).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Play' }));
    expect(onPlay).toHaveBeenCalledWith(made);
  });

  it('names the mods that will not start on a phone', async () => {
    backend((cmd) =>
      cmd === 'transfer_take_open' ? { ...offer, pcOnly: ['Physics Mod', 'Other'] } : null,
    );
    render(<TakeFromComputer link="x" onPlay={vi.fn()} onClose={vi.fn()} />);
    expect(
      await screen.findByText(
        `2 mods are computer-only and won’t run here: ${isolate('Physics Mod')}, ${isolate('Other')}`,
      ),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Take' })).toBeEnabled();
  });

  it('does not take what does not fit', async () => {
    backend((cmd) => (cmd === 'transfer_take_open' ? { ...offer, freeBytes: 1000 * MIB } : null));
    render(<TakeFromComputer link="x" onPlay={vi.fn()} onClose={vi.fn()} />);
    expect(await screen.findByText(/Not enough space: you need 3\.0 GiB/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Take' })).toBeDisabled();
  });
});
