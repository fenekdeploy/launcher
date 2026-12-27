import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import type {
  AccountSummary,
  AppSnapshot,
  InstanceSummary,
  MutationRequest,
  SettingsPatch,
} from '../../lib/contracts';
import { accountFixture, instanceFixture, snapshotFixture } from '../../test/fixtures';
import { type WelcomeNext, Welcome } from './Welcome';

/** The welcome over a core that keeps what it is sent, as the real one does. */
function setup(account: AccountSummary = accountFixture()) {
  const calls: { cmd: string; payload: unknown; args: unknown }[] = [];
  let snapshot: AppSnapshot = snapshotFixture({
    account,
    instances: [],
    microsoftClientId: 'configured_unverified',
  });
  snapshot = {
    ...snapshot,
    settings: {
      ...snapshot.settings,
      onboarding: { welcomeDone: false, checklist: false, done: [], hintsSeen: [] },
    },
  };
  let show: (next: AppSnapshot) => void = () => undefined;
  const change = (next: Partial<AccountSummary>) => {
    snapshot = { ...snapshot, account: { ...snapshot.account, ...next } };
    queueMicrotask(() => {
      show(snapshot);
    });
  };
  mockIPC((cmd, args) => {
    const payload = (args as { request?: MutationRequest<unknown> } | undefined)?.request?.payload;
    calls.push({ cmd, payload, args });
    switch (cmd) {
      case 'add_notoken_profile': {
        const profile = { id: 'name-1', name: (payload as { name: string }).name };
        change({ notokenProfiles: [profile] });
        return profile;
      }
      case 'set_default_profile':
        change({
          defaultProfile: (payload as { profile: AccountSummary['defaultProfile'] }).profile,
        });
        return null;
      case 'begin_login':
        change({ loginOperationId: 'op-1' });
        return { operationId: 'op-1' };
      case 'cancel_login':
        change({ loginOperationId: null });
        return null;
      case 'set_app_settings':
        return snapshot.settings;
      case 'list_supported_versions':
        return {
          versions: [],
          fetchedAt: null,
          stale: false,
          error: null,
          latestRelease: '26.3',
          latestSnapshot: null,
        };
      case 'mods_search':
        return { hits: [], total: 0, offset: 0, limit: 3 };
      case 'create_instance': {
        const { displayName, versionId } = payload as { displayName: string; versionId: string };
        const made: InstanceSummary = instanceFixture({ displayName, versionId });
        snapshot = { ...snapshot, instances: [made] };
        return made;
      }
      default:
        return null;
    }
  });
  const done = vi.fn<(next: WelcomeNext) => void>();
  function Page() {
    const [now, setNow] = useState(snapshot);
    show = setNow;
    return <Welcome snapshot={now} onDone={done} />;
  }
  render(<Page />);
  return {
    calls,
    done,
    /** What the core is told from outside the page, such as a sign-in that ended. */
    change,
    settingsSent: () =>
      calls.filter((c) => c.cmd === 'set_app_settings').map((c) => c.payload as SettingsPatch),
  };
}

describe('Welcome', () => {
  it('says that using the launcher accepts the terms, and opens both pages', async () => {
    const { calls } = setup();
    expect(screen.getByText(/By using the launcher, you accept:/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Terms of use' }));
    fireEvent.click(screen.getByRole('button', { name: 'Privacy policy' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'open_external').map((c) => c.args)).toEqual([
        { link: 'terms' },
        { link: 'privacy' },
      ]);
    });
  });

  it('sets a typed name as the one who plays and goes on to step 2', async () => {
    const { calls } = setup();
    const name = screen.getByRole('textbox', { name: 'Nick' });
    fireEvent.change(name, { target: { value: 'x' } });
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(await screen.findByText('Use 3 to 16 Latin letters, digits or _.')).toBeTruthy();
    expect(calls.some((c) => c.cmd === 'add_notoken_profile')).toBe(false);

    fireEvent.change(name, { target: { value: 'Steve_1' } });
    fireEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(
      await screen.findByRole('heading', { name: 'What do you want to play, ⁨Steve_1⁩?' }),
    ).toBeTruthy();
    expect(calls.find((c) => c.cmd === 'add_notoken_profile')?.payload).toEqual({
      name: 'Steve_1',
    });
    expect(calls.find((c) => c.cmd === 'set_default_profile')?.payload).toEqual({
      profile: { kind: 'notoken', id: 'name-1' },
    });
  });

  it('waits for Microsoft in its own card, without letting Next on, and cancels', async () => {
    const { calls } = setup();
    fireEvent.click(screen.getByRole('button', { name: 'Sign in with Microsoft' }));
    expect((await screen.findByRole('status')).textContent).toContain(
      'Finish signing in in your browser.',
    );
    // The step stays as it is while the browser is open: nothing moves.
    expect(screen.getByRole('heading', { name: 'What’s your in-game nick?' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Next' }).getAttribute('aria-disabled')).toBe('true');

    fireEvent.click(screen.getByRole('button', { name: /cancel/i }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'cancel_login')?.payload).toEqual({
        operationId: 'op-1',
      });
    });
    expect(await screen.findByRole('heading', { name: 'What’s your in-game nick?' })).toBeTruthy();
  });

  it('says when the Microsoft account has no game, and offers a name instead', async () => {
    const { change } = setup();
    fireEvent.click(screen.getByRole('button', { name: 'Sign in with Microsoft' }));
    await screen.findByRole('status');
    act(() => {
      change({
        loginOperationId: null,
        loginError: {
          code: 'NO_GAME_ACCESS',
          message: 'No game.',
          retryable: false,
          diagnosticId: 'diag-1',
        },
      });
    });
    expect(
      await screen.findByRole('heading', { name: 'Signed in, but you don’t own the game' }),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Play with a nick' }));
    expect(screen.getByRole('textbox', { name: 'Nick' })).toBeTruthy();
  });

  it('keeps the launcher account buttons uncovered when idle and marks them inert while waiting', async () => {
    const { calls, change } = setup();
    const signIn = screen.getByRole('button', { name: 'Sign in' });
    const register = screen.getByRole('button', { name: 'Create account' });
    const row = signIn.parentElement;
    const swap = row?.parentElement;
    // The waiting slot shares the same grid cell; while idle it must not sit over the buttons.
    expect(swap?.children).toHaveLength(1);
    expect(row?.hasAttribute('inert')).toBe(false);

    fireEvent.click(signIn);
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'launcher_account_open')).toHaveLength(1);
      expect(row?.hasAttribute('inert')).toBe(false);
    });
    fireEvent.click(register);
    await waitFor(() => {
      expect(
        calls
          .filter((c) => c.cmd === 'launcher_account_open')
          .map((c) => (c.args as { screen: string }).screen),
      ).toEqual(['login', 'register']);
    });

    act(() => {
      change({
        launcherAccount: {
          ...accountFixture().launcherAccount,
          signingIn: true,
        },
      });
    });
    expect(await screen.findByRole('status')).toBeTruthy();
    expect(swap?.children).toHaveLength(2);
    expect(row?.hasAttribute('data-off')).toBe(true);
    expect(row?.hasAttribute('inert')).toBe(true);
    // A closed browser tab tells nothing: "Cancel" gives the buttons back.
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'launcher_account_cancel')).toBe(true);
    });
  });

  it('shows a sign-in that ends after choosing another way as who plays', async () => {
    const { change } = setup(
      accountFixture({
        notokenProfiles: [{ id: 'name-1', name: 'Tester' }],
        defaultProfile: { kind: 'notoken', id: 'name-1' },
      }),
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Back' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Choose another way' }));
    expect(await screen.findByRole('textbox', { name: 'Nick' })).toBeTruthy();
    act(() => {
      change({
        launcherAccount: { ...accountFixture().launcherAccount, id: 'own-1', nick: 'Alex' },
        defaultProfile: { kind: 'launcher', id: 'own-1' },
      });
    });
    await waitFor(() => {
      expect(screen.queryByRole('textbox', { name: 'Nick' })).toBeNull();
    });
    expect(screen.getByRole('button', { name: 'Choose another way' })).toBeTruthy();
  });

  it('opens at step 2 for someone already set to play, and skipping marks it gone through', async () => {
    const { done, settingsSent } = setup(
      accountFixture({
        notokenProfiles: [{ id: 'name-1', name: 'Tester' }],
        defaultProfile: { kind: 'notoken', id: 'name-1' },
      }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Skip, I’ll look around' }));
    await waitFor(() => {
      expect(done).toHaveBeenCalledWith({ kind: 'feed' });
    });
    expect(settingsSent()).toContainEqual({ onboarding: { welcomeDone: true, checklist: true } });
  });

  it('makes the latest release in one press', async () => {
    const { calls, done } = setup(
      accountFixture({
        notokenProfiles: [{ id: 'name-1', name: 'Tester' }],
        defaultProfile: { kind: 'notoken', id: 'name-1' },
      }),
    );
    await screen.findByText('Minecraft 26.3');
    fireEvent.click(screen.getByRole('button', { name: 'Download and start' }));
    await waitFor(() => {
      expect(done).toHaveBeenCalledWith({ kind: 'feed' });
    });
    expect(calls.find((c) => c.cmd === 'create_instance')?.payload).toMatchObject({
      displayName: 'Minecraft 26.3',
      versionId: '26.3',
    });
  });

  it('leads to the bring-in page when that is chosen', async () => {
    const { done } = setup(
      accountFixture({
        notokenProfiles: [{ id: 'name-1', name: 'Tester' }],
        defaultProfile: { kind: 'notoken', id: 'name-1' },
      }),
    );
    fireEvent.click(screen.getByRole('radio', { name: /Bring your own/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Choose what to bring' }));
    await waitFor(() => {
      expect(done).toHaveBeenCalledWith({ kind: 'bringIn' });
    });
  });
});
