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
  moving: null,
  transfer: null,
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
  moving: null,
  transfer: null,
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
    cloud: { provider: 'onedrive', used: 420 * 1024 * 1024, worlds: 3, list: [] },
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
    expect(screen.getByRole('radio', { name: /Google Drive/ })).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Connect OneDrive' }));
    expect(pick).not.toBeInTheDocument();
    expect(await screen.findByRole('dialog', { name: 'Sign in to OneDrive' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Open again' }));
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

  it('connects Google Drive and names it on the card and in its problems', async () => {
    const google: SyncView = {
      ...worlds,
      cloud: { provider: 'google', used: null, worlds: 2, list: [] },
      cloudProblem: 'cloud_full',
    };
    const calls = mock({
      sync_state: () => worlds,
      sync_cloud_connect: () => google,
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Choose a cloud' }));
    fireEvent.click(screen.getByRole('radio', { name: /Google Drive/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Connect Google Drive' }));
    expect(await screen.findByText(/hidden folder in your Google Drive/)).toBeVisible();
    expect(calls.find((c) => c.cmd === 'sync_cloud_connect')?.args).toEqual({
      provider: 'google',
    });
    expect(screen.getByText('Your Google Drive is full.', { exact: false })).toBeVisible();
    expect(screen.queryByText(/OneDrive/)).toBeNull();
  });

  it('offers another account of the cloud when worlds are not in this one', async () => {
    const elsewhere: SyncView = {
      ...worlds,
      cloud: { provider: 'google', used: null, worlds: 1, list: [] },
      cloudProblem: 'other_account',
    };
    const calls = mock({ sync_state: () => elsewhere, sync_cloud_connect: () => elsewhere });
    render(<SyncSettings account={account} />);
    expect(await screen.findByText(/aren’t in this Google Drive account/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Connect another account' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'sync_cloud_connect')?.args).toEqual({
        provider: 'google',
      });
    });
  });

  it('names the connected cloud when a later step fails', async () => {
    mock({
      sync_state: () => ({
        ...worlds,
        cloud: {
          provider: 'google',
          used: null,
          worlds: 1,
          list: [
            { key: 'k', name: 'Castle', install: 'Creative', bytes: 1, device: null, here: false },
          ],
        },
      }),
      sync_world_bring: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- the core refuses with the bare word
        throw 'later';
      },
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Download' }));
    expect(await screen.findByText(/Google Drive didn’t respond/)).toBeVisible();
    expect(screen.queryByText(/OneDrive/)).toBeNull();
  });

  it('says where the worlds are when another cloud holds them', async () => {
    mock({
      sync_state: () => ({
        ...worlds,
        cloud: { provider: 'google', used: null, worlds: 4, list: [] },
        cloudProblem: 'in_onedrive',
      }),
    });
    render(<SyncSettings account={account} />);
    expect(await screen.findByText(/Your worlds are in OneDrive/)).toBeVisible();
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
    fireEvent.click(screen.getByRole('button', { name: 'Connect OneDrive' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.queryByText(/OneDrive wasn’t connected/)).toBeNull();
    answer = 'declined';
    fireEvent.click(screen.getByRole('button', { name: 'Choose a cloud' }));
    fireEvent.click(screen.getByRole('button', { name: 'Connect OneDrive' }));
    expect(await screen.findByText(/OneDrive wasn’t connected/)).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'sync_cloud_connect')).toHaveLength(2);
  });

  it('lists the worlds in the cloud and downloads one not here', async () => {
    const list = [
      { key: 'k-here', name: 'Island', install: 'Survival', bytes: 2048, device: null, here: true },
      {
        key: 'k-away',
        name: 'Castle',
        install: 'Creative',
        bytes: 4096,
        device: 'Honor 200',
        here: false,
      },
    ];
    const cloud = { provider: 'onedrive' as const, used: 6144, worlds: 2 };
    const shown: SyncView = { ...worlds, cloud: { ...cloud, list } };
    const calls = mock({
      sync_state: () => shown,
      sync_world_bring: () => ({
        ...shown,
        cloud: { ...cloud, list: list.map((w) => ({ ...w, here: true })) },
      }),
    });
    render(<SyncSettings account={account} />);
    expect(await screen.findByText('Castle')).toBeVisible();
    expect(screen.getByText(/from Honor 200/)).toBeVisible();
    expect(screen.getAllByRole('button', { name: 'Download' })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Download' }));
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Download' })).toBeNull();
    });
    expect(calls.find((c) => c.cmd === 'sync_world_bring')?.args).toEqual({ key: 'k-away' });
  });

  it('moves the worlds from the other cloud and says when it is done', async () => {
    let finish: (v: SyncView) => void = () => undefined;
    const google: SyncView = {
      ...worlds,
      cloud: { provider: 'google', used: null, worlds: 2, list: [] },
      cloudProblem: 'in_onedrive',
    };
    const calls = mock({
      sync_state: () => google,
      sync_cloud_move: () =>
        new Promise<SyncView>((resolve) => {
          finish = resolve;
        }),
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Move to Google Drive' }));
    expect(screen.getByRole('dialog', { name: 'Move your worlds to Google Drive?' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Move' }));
    expect(await screen.findByRole('dialog', { name: 'Sign in to OneDrive' })).toBeVisible();
    finish({ ...google, cloudProblem: null });
    expect(await screen.findByRole('dialog', { name: 'All done' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(calls.map((c) => c.cmd)).toContain('sync_cloud_move');
  });

  it('brings back a move that runs while the screen opens', async () => {
    mock({
      sync_state: () => ({
        ...worlds,
        cloud: { provider: 'google', used: null, worlds: 2, list: [] },
        cloudProblem: 'in_onedrive',
        moving: {
          stage: 'moving',
          done: 0,
          count: 2,
          name: 'Island',
          bytes: 256 * 1024 * 1024,
          total: 1024 * 1024 * 1024,
        },
      }),
    });
    render(<SyncSettings account={account} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Moving your worlds · 25%' }));
    expect(screen.getByRole('dialog', { name: 'Moving your worlds' })).toBeVisible();
    expect(screen.getByText(/256\.0 MiB of 1\.0 GiB/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Hide' }));
    expect(screen.queryByRole('dialog')).toBeNull();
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
