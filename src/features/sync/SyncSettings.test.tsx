import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { LauncherAccountView, SyncView } from '../../lib/contracts';
import { SyncSettings } from './SyncSettings';

type Call = { cmd: string; args: Record<string, unknown> };

function mock(answers: Record<string, (args: Record<string, unknown>) => unknown>) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    const given = (args ?? {}) as Record<string, unknown>;
    calls.push({ cmd, args: given });
    const answer = answers[cmd];
    return answer === undefined ? null : answer(given);
  });
  return calls;
}

const account: LauncherAccountView = {
  id: 'acc',
  nick: 'Anya',
  emailVerified: true,
  signingIn: false,
  needsSignIn: false,
  problem: null,
  phoneOperationId: null,
};

const parts = { settings: true, installs: true, worlds: false };
const off: SyncView = {
  on: false,
  device: null,
  devices: [],
  last: null,
  problem: null,
  parts,
  came: {},
  cloudProblem: null,
  cloud: null,
};
const HERE = 'AAAAAAAAAAAAAAAAAAAAAA';
const PHONE = 'BBBBBBBBBBBBBBBBBBBBBB';
const on: SyncView = {
  on: true,
  device: HERE,
  devices: [
    { id: HERE, name: 'DESKTOP-ANYA', kind: 'pc', created: 1, seen: 2 },
    { id: PHONE, name: 'Honor 200', kind: 'phone', created: 1, seen: 2 },
  ],
  last: Math.floor(Date.now() / 1000),
  problem: null,
  parts,
  came: {},
  cloudProblem: null,
  cloud: null,
};

describe('SyncSettings', () => {
  it('asks to sign in to the launcher account first', () => {
    const calls = mock({ sync_state: () => off });
    render(<SyncSettings account={{ ...account, id: null, nick: null }} />);
    fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
    expect(screen.queryByRole('switch')).toBeNull();
    expect(calls.some((c) => c.cmd === 'launcher_account_open')).toBe(true);
  });

  it('turns sync on and lists the account’s devices', async () => {
    const calls = mock({ sync_state: () => off, sync_turn_on: () => on });
    render(<SyncSettings account={account} />);
    const sw = await screen.findByRole('switch', { name: 'Sync this device' });
    await waitFor(() => {
      expect(sw).not.toHaveAttribute('aria-busy', 'true');
    });
    expect(sw).not.toBeChecked();
    fireEvent.click(sw);
    expect(await screen.findByText('Honor 200')).toBeVisible();
    expect(screen.getByText('This device')).toBeVisible();
    expect(sw).toBeChecked();
    expect(calls.map((c) => c.cmd)).toContain('sync_turn_on');
  });

  it('forgets another device only after the question', async () => {
    const calls = mock({
      sync_state: () => on,
      sync_forget_device: () => ({ ...on, devices: on.devices.slice(0, 1) }),
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Forget' }));
    expect(calls.some((c) => c.cmd === 'sync_forget_device')).toBe(false);
    const ask = screen.getByRole('alertdialog', { name: 'Honor 200' });
    fireEvent.click(ask.querySelector('button') as HTMLButtonElement);
    await waitFor(() => {
      expect(screen.queryByText('Honor 200')).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'sync_forget_device')?.args).toEqual({ device: PHONE });
  });

  it('says why a turn-on failed in fixed words', async () => {
    mock({
      sync_state: () => off,
      sync_turn_on: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core refuses with the bare word
        throw 'signed_out';
      },
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('switch', { name: 'Sync this device' }));
    expect(
      await screen.findByText('Sign in to your launcher account again to keep syncing.'),
    ).toBeVisible();
  });

  it('lets the player keep installations on this device only', async () => {
    const calls = mock({
      sync_state: () => on,
      sync_set_parts: (args) => ({ ...on, parts: args.parts }),
    });
    render(<SyncSettings account={account} />);
    const installs = await screen.findByRole('checkbox', { name: 'Installations' });
    const settings = screen.getByRole('checkbox', { name: 'Launcher and game settings' });
    expect(installs).toBeChecked();
    expect(settings).toBeChecked();
    fireEvent.click(installs);
    await waitFor(() => {
      expect(screen.getByRole('checkbox', { name: 'Installations' })).not.toBeChecked();
    });
    expect(calls.find((c) => c.cmd === 'sync_set_parts')?.args).toEqual({
      parts: { settings: true, installs: false, worlds: false },
    });
    expect(screen.getByRole('checkbox', { name: 'Launcher and game settings' })).toBeChecked();
    expect(screen.getByText(/For parental control, play time is always added up/)).toBeVisible();
  });

  it('sends worlds only with their installations', async () => {
    const calls = mock({
      sync_state: () => ({ ...on, parts: { settings: true, installs: true, worlds: true } }),
      sync_set_parts: (args) => ({ ...on, parts: args.parts }),
    });
    render(<SyncSettings account={account} />);
    expect(await screen.findByRole('checkbox', { name: 'Worlds' })).toBeChecked();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Installations' }));
    await waitFor(() => {
      expect(screen.getByRole('checkbox', { name: 'Worlds' })).toBeDisabled();
    });
    expect(calls.find((c) => c.cmd === 'sync_set_parts')?.args).toEqual({
      parts: { settings: true, installs: false, worlds: false },
    });
    expect(screen.queryByText('Where worlds are kept')).toBeNull();
  });

  const worlds = { ...on, parts: { settings: true, installs: true, worlds: true } };
  const connected: SyncView = {
    ...worlds,
    cloud: { provider: 'onedrive', used: 420 * 1024 * 1024, worlds: 3 },
  };

  it('connects OneDrive in the browser and shows what it keeps', async () => {
    let finish: (v: SyncView) => void = () => undefined;
    const calls = mock({
      sync_state: () => worlds,
      sync_cloud_connect: () =>
        new Promise<SyncView>((resolve) => {
          finish = resolve;
        }),
      sync_cloud_reopen: () => true,
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose a cloud' }));
    const pick = screen.getByRole('dialog', { name: 'Where to keep worlds' });
    expect(screen.getByRole('radio', { name: /OneDrive/ })).toBeChecked();
    expect(screen.getByRole('radio', { name: /Google Drive/ })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
    expect(pick).not.toBeInTheDocument();
    expect(await screen.findByRole('dialog', { name: 'Sign in using your browser' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open the browser again' }));
    expect(calls.find((c) => c.cmd === 'sync_cloud_connect')?.args).toEqual({
      provider: 'onedrive',
    });
    finish(connected);
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(screen.getByText('OneDrive')).toBeVisible();
    expect(screen.getByText('3')).toBeVisible();
    expect(screen.getByText(/420/)).toBeVisible();
    expect(screen.getByText(/Apps\/Fenek/)).toBeVisible();
    expect(calls.map((c) => c.cmd)).toContain('sync_cloud_reopen');
  });

  it('cancels the sign-in quietly and says a refusal', async () => {
    let answer = 'cancelled';
    const calls = mock({
      sync_state: () => worlds,
      sync_cloud_connect: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core refuses with the bare word
        throw answer;
      },
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose a cloud' }));
    fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByText(/OneDrive wasn’t connected/)).toBeNull();
    answer = 'declined';
    fireEvent.click(screen.getByRole('button', { name: 'Choose a cloud' }));
    fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
    expect(await screen.findByText(/OneDrive wasn’t connected/)).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'sync_cloud_connect')).toHaveLength(2);
  });

  it('forgets the cloud here on «No cloud»', async () => {
    const calls = mock({
      sync_state: () => connected,
      sync_cloud_disconnect: () => worlds,
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Change' }));
    fireEvent.click(screen.getByRole('radio', { name: /No cloud/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(await screen.findByRole('button', { name: 'Choose a cloud' })).toBeVisible();
    expect(calls.map((c) => c.cmd)).toContain('sync_cloud_disconnect');
  });
});
