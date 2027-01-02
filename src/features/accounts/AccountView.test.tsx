import { LAUNCHER_ACCOUNT_PROBLEMS } from '../../lib/contracts';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { strings } from '../../lib/strings';
import { describe, expect, it, vi } from 'vitest';
import type {
  AccountSummary,
  AppSnapshot,
  LauncherAccountView,
  LauncherError,
  MicrosoftAccount,
} from '../../lib/contracts';
import { accountFixture, instanceFixture, snapshotFixture } from '../../test/fixtures';
import { guardPlayers, playerReady } from '../../lib/launchCheck';
import { onShowFriends } from '../friends/showChat';
import { PlayAs } from '../instances/PlayAs';
import { AccountView } from './AccountView';

const HEAD = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAI';

type Calls = { cmd: string; args: unknown }[];

function snapshotWith(
  account: Partial<AccountSummary>,
  overrides: Partial<AppSnapshot> = {},
): AppSnapshot {
  const base = snapshotFixture({ microsoftClientId: 'configured_unverified', ...overrides });
  // From no one at all: each test adds who it needs.
  return { ...base, account: accountFixture(account) };
}

function setup(
  account: Partial<AccountSummary>,
  overrides: Partial<AppSnapshot> = {},
  answers: Record<string, unknown> = {},
) {
  const calls: Calls = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd in answers) {
      const answer = answers[cmd];
      // The core rejects with the problem's name, a plain string.
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (answer instanceof Error) throw answer.message;
      return answer;
    }
    if (cmd === 'skins_microsoft_heads') return {};
    if (cmd === 'begin_login') return { operationId: 'op-1' };
    if (cmd === 'add_notoken_profile') return { id: 'p-1', name: 'Alex' };
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  const snapshot = snapshotWith(account, overrides);
  const view = render(<AccountView snapshot={snapshot} />);
  return { calls, rerender: view.rerender, snapshot };
}

const named = (cmd: string, calls: Calls) => calls.filter((c) => c.cmd === cmd);
const payloads = (cmd: string, calls: Calls) =>
  named(cmd, calls).map((c) => (c.args as { request: { payload: unknown } }).request.payload);

/** The table row of a player, by its name (the first, if two share it). */
function row(name: string): HTMLElement {
  // The launcher account's nick is also the profile's title above the table.
  const item = screen
    .getAllByText(name)
    .map((found) => found.closest('li'))
    .find((found) => found !== null);
  if (item === undefined) throw new Error(`no row for ${name}`);
  return item;
}

function microsoft(overrides: Partial<MicrosoftAccount> = {}): MicrosoftAccount {
  return {
    profileId: 'steve',
    profileName: 'Steve_Test',
    state: 'verified_access',
    error: null,
    ...overrides,
  };
}

function launcher(overrides: Partial<LauncherAccountView> = {}): LauncherAccountView {
  return {
    id: 'acc-1',
    nick: 'Steve_2',
    emailVerified: true,
    signingIn: false,
    needsSignIn: false,
    problem: null,
    phoneOperationId: null,
    ...overrides,
  };
}

/** Opens a ⋯ or the Add player menu and picks an item. */
function choose(menu: string, item: string, inside: HTMLElement = document.body) {
  fireEvent.click(within(inside).getByRole('button', { name: menu }));
  fireEvent.click(screen.getByRole('menuitem', { name: new RegExp(`^${item}`) }));
}

const players: Partial<AccountSummary> = {
  accounts: [microsoft()],
  notokenProfiles: [{ id: 'nt-1', name: 'Tester' }],
  launcherAccount: launcher(),
  defaultProfile: { kind: 'microsoft', id: 'steve' },
};

describe('Accounts: first open', () => {
  it('offers the three ways to play when no one is added', async () => {
    const { calls } = setup({});
    expect(screen.getByRole('heading', { name: 'Microsoft account' })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Fenek account' })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'Name only' })).toBeVisible();
    expect(screen.queryByLabelText(/password/i)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Sign in with Microsoft' }));
    await waitFor(() => {
      expect(named('begin_login', calls)).toHaveLength(1);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Create account' }));
    await waitFor(() => {
      expect(named('launcher_account_open', calls)[0]?.args).toEqual({
        screen: 'register',
        title: 'Create launcher account',
      });
    });
  });

  it('adds a name right in its card', async () => {
    const { calls } = setup({});
    fireEvent.change(screen.getByRole('textbox', { name: 'Player name' }), {
      target: { value: ' Alex ' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(payloads('add_notoken_profile', calls)).toEqual([{ name: 'Alex' }]);
    });
  });

  it('shows where a player is added when Play finds nobody', () => {
    const unguard = guardPlayers({ has: () => false, missing: () => undefined });
    try {
      // Pressed elsewhere: Accounts opens with the name field taking the caret.
      expect(playerReady(null)).toBe(false);
      const { rerender, snapshot } = setup({});
      const field = screen.getByRole('textbox', { name: 'Player name' });
      expect(field).toHaveFocus();
      // Pressed on Accounts itself, after the focus went elsewhere.
      field.blur();
      rerender(<AccountView snapshot={snapshot} />);
      act(() => {
        expect(playerReady(null)).toBe(false);
      });
      expect(field).toHaveFocus();
      // Only a launch asks: a later visit leaves the focus alone.
      field.blur();
      rerender(<AccountView snapshot={{ ...snapshot }} />);
      expect(field).not.toHaveFocus();
    } finally {
      unguard();
    }
  });

  it('says why a name is refused, by the field', async () => {
    const refusal: LauncherError = {
      code: 'INVALID_INPUT',
      message: 'A player name has 3 to 16 Latin letters, digits or underscores.',
      retryable: false,
      diagnosticId: 'd',
    };
    mockIPC((cmd) => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (cmd === 'add_notoken_profile') throw refusal;
      return null;
    });
    render(<AccountView snapshot={snapshotWith({})} />);
    const field = screen.getByRole('textbox', { name: 'Player name' });
    fireEvent.change(field, { target: { value: '<b>x' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/3 to 16 Latin letters/);
    expect(field).toHaveAttribute('aria-invalid', 'true');
  });

  it('has no Microsoft sign-in in a build without an application ID', () => {
    setup({}, { microsoftClientId: 'not_configured' });
    expect(screen.getByText(/Sign-in isn’t available in this build because/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Sign in with Microsoft' })).toBeNull();
  });

  it('keeps offline closed until someone who owns Minecraft signs in', () => {
    const { calls } = setup({ fullGameAllowed: false });
    const mode = screen.getByRole('radiogroup', { name: 'Play without Microsoft' });
    // Offline comes first, the demo second.
    expect(within(mode).getAllByRole('radio')).toEqual([
      within(mode).getByRole('radio', { name: 'Offline' }),
      within(mode).getByRole('radio', { name: 'Demo' }),
    ]);
    expect(within(mode).getByRole('radio', { name: 'Offline' })).toBeDisabled();
    expect(within(mode).getByRole('radio', { name: 'Demo' })).toBeChecked();
    fireEvent.keyDown(within(mode).getByRole('radio', { name: 'Demo' }), { key: 'ArrowLeft' });
    expect(named('set_app_settings', calls)).toHaveLength(0);
    expect(screen.getByText(/Offline mode unlocks once you add a Microsoft/)).toBeVisible();
  });
});

describe('Accounts: the players table', () => {
  it('lists everyone who plays in one table, with the default marked', () => {
    setup(players, {
      instances: [
        instanceFixture({ id: '00000000-0000-4000-8000-000000000001', profile: null }),
        instanceFixture({
          id: '00000000-0000-4000-8000-000000000002',
          profile: { kind: 'notoken', id: 'nt-1' },
        }),
      ],
    });
    expect(screen.getByRole('heading', { name: 'Who’s playing 3' })).toBeVisible();
    expect(within(row('Steve_Test')).getByText('Microsoft')).toBeVisible();
    expect(within(row('Steve_2')).getByText('Fenek account')).toBeInTheDocument();
    expect(within(row('Tester')).getByText('No account')).toBeVisible();
    // The default plays the installations that name no one; another plays its own.
    expect(within(row('Steve_Test')).getAllByText('1 installation')[0]).toBeInTheDocument();
    expect(within(row('Tester')).getAllByText('1 installation')[0]).toBeInTheDocument();
    expect(within(row('Steve_2')).getAllByText('No installations')[0]).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'Default player: Steve_Test' })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'Default player: Tester' })).not.toBeChecked();
    // What the mark means, with who it is now, opens from the heading's "?".
    fireEvent.click(screen.getByRole('button', { name: 'Help: Who’s playing' }));
    expect(
      screen.getByText(/use the default player\. Right now that’s Steve_Test \(Microsoft\)/),
    ).toBeVisible();
  });

  it('chooses the default with its radio', async () => {
    const { calls } = setup(players);
    fireEvent.click(screen.getByRole('radio', { name: 'Default player: Tester' }));
    await waitFor(() => {
      expect(payloads('set_default_profile', calls)).toEqual([
        { profile: { kind: 'notoken', id: 'nt-1' } },
      ]);
    });
  });

  it('says who plays when no one is marked', () => {
    setup({ ...players, defaultProfile: null });
    fireEvent.click(screen.getByRole('button', { name: 'Help: Who’s playing' }));
    expect(screen.getByText(/No default player is set,/)).toBeVisible();
  });

  it('shows what each plays: the full game, or the demo and offline as switched', () => {
    setup(
      { ...players, fullGameAllowed: true },
      { settings: { ...snapshotFixture().settings, notokenOffline: true } },
    );
    expect(within(row('Steve_Test')).getAllByText(/Full game/)[0]).toBeInTheDocument();
    expect(within(row('Tester')).getAllByText(/Offline/)[0]).toBeInTheDocument();
    expect(within(row('Steve_2')).getAllByText(/Demo/)[0]).toBeInTheDocument();
  });

  it('removes a Microsoft account only after its question', async () => {
    const { calls } = setup(players);
    choose('More actions: Steve_Test', 'Remove from launcher');
    const question = screen.getByRole('alertdialog', {
      name: 'Remove Steve_Test from the launcher?',
    });
    expect(question).toHaveTextContent('Your Microsoft account and the game won’t be affected.');
    fireEvent.click(within(question).getByRole('button', { name: 'Cancel' }));
    expect(named('sign_out', calls)).toHaveLength(0);
    choose('More actions: Steve_Test', 'Remove from launcher');
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove' }),
    );
    await waitFor(() => {
      expect(payloads('sign_out', calls)).toEqual([{ profileId: 'steve' }]);
    });
  });

  it('removes a name after its question', async () => {
    const { calls } = setup(players);
    choose('More actions: Tester', 'Remove name');
    fireEvent.click(
      within(screen.getByRole('alertdialog', { name: 'Remove the name Tester?' })).getByRole(
        'button',
        { name: 'Remove' },
      ),
    );
    await waitFor(() => {
      expect(payloads('remove_notoken_profile', calls)).toEqual([{ profileId: 'nt-1' }]);
    });
  });

  it('hands the focus to the chosen radio when the row that had it goes', async () => {
    const { rerender } = setup(players);
    choose('More actions: Tester', 'Remove name');
    const question = screen.getByRole('alertdialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Remove' }));
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).toBeNull();
    });
    (document.activeElement as HTMLElement | null)?.blur();
    rerender(<AccountView snapshot={snapshotWith({ ...players, notokenProfiles: [] })} />);
    expect(screen.getByRole('radio', { name: 'Default player: Steve_Test' })).toHaveFocus();
  });

  it('opens Skins and account pages from a Microsoft account menu without Check access', async () => {
    const calls: Calls = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    let openedSkins = 0;
    render(
      <AccountView
        snapshot={snapshotWith(players)}
        onOpenSkins={() => {
          openedSkins += 1;
        }}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Steve_Test' }));
    expect(screen.queryByRole('menuitem', { name: /Check access/i })).toBeNull();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Change skin' }));
    expect(openedSkins).toBe(1);
    choose('More actions: Steve_Test', 'Microsoft family settings');
    await waitFor(() => {
      expect(named('open_external', calls)[0]?.args).toEqual({ link: 'family_settings' });
    });
  });

  it.each([
    [true, true, null],
    [false, true, strings.parental.multiplayerOff],
    [true, false, strings.parental.chatOff],
    [false, false, strings.parental.multiplayerOff],
  ])(
    'servers allowed %s, chat allowed %s: says what the family turned off',
    (multiplayer, chat, said) => {
      setup({ ...players, accounts: [microsoft({ family: { multiplayer, chat } })] });
      const steve = row('Steve_Test');
      for (const text of [strings.parental.multiplayerOff, strings.parental.chatOff]) {
        if (text === said) expect(within(steve).getByText(text)).toBeVisible();
        else expect(within(steve).queryByText(text)).toBeNull();
      }
    },
  );

  it('asks an account whose sign-in ended to sign in again, in its row', async () => {
    const { calls } = setup({
      ...players,
      accounts: [microsoft({ state: 'reauth_required' })],
      defaultProfile: { kind: 'notoken', id: 'nt-1' },
    });
    const steve = row('Steve_Test');
    expect(within(steve).getByText('Sign-in required')).toBeVisible();
    expect(within(steve).getByText(/Microsoft needs you to sign/)).toBeVisible();
    expect(within(steve).queryByRole('button', { name: 'Check again' })).toBeNull();
    fireEvent.click(within(steve).getByRole('button', { name: 'Sign in again' }));
    await waitFor(() => {
      expect(named('begin_login', calls)).toHaveLength(1);
    });
  });

  it('keeps no access apart from an outage, with only the pages that help', async () => {
    const { calls } = setup({
      accounts: [
        microsoft({ state: 'no_access' }),
        microsoft({ profileId: 'alex', profileName: 'Alex_Test', state: 'service_unavailable' }),
      ],
    });
    expect(within(row('Steve_Test')).getByText('No Java Edition access')).toBeVisible();
    expect(within(row('Alex_Test')).getByText('Account service unavailable')).toBeVisible();
    expect(within(row('Alex_Test')).getByText(/not your fault/)).toBeVisible();
    expect(within(row('Alex_Test')).queryByRole('button', { name: 'Buy Minecraft' })).toBeNull();
    fireEvent.click(within(row('Steve_Test')).getByRole('button', { name: 'Buy Minecraft' }));
    await waitFor(() => {
      expect(named('open_external', calls)[0]?.args).toEqual({ link: 'buy_minecraft' });
    });
    fireEvent.click(within(row('Alex_Test')).getByRole('button', { name: 'Check again' }));
    await waitFor(() => {
      expect(payloads('verify_account', calls)).toEqual([{ profileId: 'alex' }]);
    });
  });

  it('says a failed check once, as the account says it', async () => {
    const error: LauncherError = {
      code: 'NO_GAME_ACCESS',
      message: 'This Microsoft account does not currently have access.',
      retryable: false,
      diagnosticId: 'd',
    };
    mockIPC((cmd) => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error
      if (cmd === 'verify_account') throw error;
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    render(
      <AccountView
        snapshot={snapshotWith({ accounts: [microsoft({ state: 'no_access', error })] })}
      />,
    );
    fireEvent.click(within(row('Steve_Test')).getByRole('button', { name: 'Check again' }));
    await waitFor(() => {
      expect(within(row('Steve_Test')).getByRole('button', { name: 'Check again' })).toBeEnabled();
    });
    expect(within(row('Steve_Test')).getAllByText(/does not currently have access/)).toHaveLength(
      1,
    );
  });

  it('shows each Microsoft account with the head the core cut from its skin', async () => {
    setup(
      { accounts: [microsoft(), microsoft({ profileId: 'alex', profileName: 'Alex_Test' })] },
      {},
      // Steve's is a PNG; Alex's answer is not one and gets the default face.
      { skins_microsoft_heads: { steve: HEAD, alex: 'javascript:alert(1)', stranger: HEAD } },
    );
    await waitFor(() => {
      expect(row('Steve_Test').querySelector('img')).toHaveAttribute('src', HEAD);
    });
    expect(row('Alex_Test').querySelector('img')).toBeNull();
  });

  it('a nick is shown as text, whatever it holds', () => {
    setup({ notokenProfiles: [{ id: 'nt-1', name: '<img src=x onerror=alert(1)>' }] });
    expect(screen.getAllByText('<img src=x onerror=alert(1)>')[0]).toBeVisible();
    expect(document.querySelector('img[src="x"]')).toBeNull();
  });
});

describe('Accounts: adding a player', () => {
  it('adds a name in a row of its own, typed in place', async () => {
    const { calls } = setup(players);
    choose('Add player', 'Name only');
    const field = screen.getByRole('textbox', { name: /Player name/ });
    expect(field).toHaveFocus();
    fireEvent.change(field, { target: { value: 'Notch_2' } });
    fireEvent.submit(field);
    await waitFor(() => {
      expect(payloads('add_notoken_profile', calls)).toEqual([{ name: 'Notch_2' }]);
    });
    await waitFor(() => {
      expect(screen.queryByRole('textbox', { name: /Player name/ })).toBeNull();
    });
  });

  it('closes the new name with Escape', () => {
    const { calls } = setup(players);
    choose('Add player', 'Name only');
    fireEvent.keyDown(screen.getByRole('textbox', { name: /Player name/ }), { key: 'Escape' });
    expect(screen.queryByRole('textbox', { name: /Player name/ })).toBeNull();
    expect(named('add_notoken_profile', calls)).toHaveLength(0);
  });

  it('signs in to Microsoft in the browser and waits in a row', async () => {
    const { calls } = setup(players);
    choose('Add player', 'Microsoft account');
    await waitFor(() => {
      expect(named('begin_login', calls)).toHaveLength(1);
    });
  });

  it('offers the launcher account only while no one is signed in to it', async () => {
    const { calls } = setup({ ...players, launcherAccount: launcher({ id: null, nick: null }) });
    choose('Add player', 'Fenek account');
    await waitFor(() => {
      expect(named('launcher_account_open', calls)[0]?.args).toEqual({
        screen: 'login',
        title: 'Launcher account: sign in',
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add player' }));
    expect(screen.getByRole('menuitem', { name: /^Fenek account/ })).toBeInTheDocument();
  });

  it('has no launcher account item once one is signed in', () => {
    setup(players);
    fireEvent.click(screen.getByRole('button', { name: 'Add player' }));
    expect(screen.queryByRole('menuitem', { name: /^Fenek account/ })).toBeNull();
    expect(screen.getByRole('menuitem', { name: /^Microsoft account/ })).toBeInTheDocument();
  });

  it('offers cancel while waiting for the browser', async () => {
    const { calls } = setup({ ...players, loginOperationId: 'op-7', loginState: 'signing_in' });
    expect(screen.getByText('Signing in to Microsoft…')).toBeVisible();
    expect(
      screen.getByText(/Finish signing in using your browser\. This/).closest('[role="status"]'),
    ).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel sign-in' }));
    await waitFor(() => {
      expect(payloads('cancel_login', calls)).toEqual([{ operationId: 'op-7' }]);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add player' }));
    expect(screen.queryByRole('menuitem', { name: /^Microsoft account/ })).toBeNull();
  });

  it('reports an incomplete sign-out with a retry, and session-only mode', async () => {
    const { calls } = setup({
      ...players,
      sessionOnly: true,
      pendingSignOuts: [{ profileId: 'gone', profileName: 'Gone_Test' }],
    });
    expect(screen.getByText(/Gone_Test: couldn’t remove the saved sign-in/)).toBeVisible();
    expect(screen.getByText(/The system password store isn’t available,/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Try removing again' }));
    await waitFor(() => {
      expect(payloads('sign_out', calls)).toEqual([{ profileId: 'gone' }]);
    });
  });
});

describe('Accounts: play without Microsoft', () => {
  it('switches the launcher account and names together', async () => {
    const { calls } = setup({ ...players, fullGameAllowed: true });
    const mode = screen.getByRole('radiogroup', { name: 'Play without Microsoft' });
    // The other mode's words hold their room unseen, so nothing moves on a change.
    expect(
      screen.getByText('The Minecraft demo: five in-game days, no multiplayer.'),
    ).toBeVisible();
    expect(screen.getByText(/The full game without an account check:/)).toHaveAttribute(
      'aria-hidden',
      'true',
    );
    fireEvent.click(within(mode).getByRole('radio', { name: 'Offline' }));
    await waitFor(() => {
      expect(payloads('set_app_settings', calls)).toEqual([
        { launcherAccountOffline: true, notokenOffline: true },
      ]);
    });
  });

  it('shows offline when either was offline before, and moves both back', async () => {
    const { calls } = setup(
      { ...players, fullGameAllowed: true },
      { settings: { ...snapshotFixture().settings, launcherAccountOffline: true } },
    );
    const mode = screen.getByRole('radiogroup', { name: 'Play without Microsoft' });
    const offline = within(mode).getByRole('radio', { name: 'Offline' });
    expect(offline).toBeChecked();
    fireEvent.keyDown(offline, { key: 'ArrowLeft' });
    await waitFor(() => {
      expect(payloads('set_app_settings', calls)).toEqual([
        { launcherAccountOffline: false, notokenOffline: false },
      ]);
    });
  });

  it('says why offline is closed and offers a Microsoft account', async () => {
    const { calls } = setup({ ...players, fullGameAllowed: false });
    expect(screen.getByText(/Offline mode unlocks once you add a Microsoft/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Add a Microsoft account' }));
    await waitFor(() => {
      expect(named('begin_login', calls)).toHaveLength(1);
    });
  });

  it('explains the two modes behind its ?', () => {
    setup(players);
    const what = screen.getByRole('button', { name: 'What this means' });
    expect(what).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(what);
    expect(what).toHaveAttribute('aria-expanded', 'true');
    expect(
      screen.getByText(/These modes are for Fenek accounts and names without an account/),
    ).toBeVisible();
  });

  it('links to the Minecraft pages in Help, opened by the core', async () => {
    const { calls } = setup(players);
    const help = screen.getByRole('region', { name: 'Help' });
    fireEvent.click(within(help).getByRole('button', { name: 'Minecraft EULA' }));
    await waitFor(() => {
      expect(named('open_external', calls)[0]?.args).toEqual({ link: 'minecraft_eula' });
    });
  });
});

describe('Accounts: the launcher account card', () => {
  const card = () => screen.getByRole('region', { name: 'Fenek account' });

  it('signs in or registers in its own window, never with a password here', async () => {
    const { calls } = setup({ ...players, launcherAccount: launcher({ id: null, nick: null }) });
    expect(screen.queryByLabelText(/password/i)).not.toBeInTheDocument();
    fireEvent.click(within(card()).getByRole('button', { name: 'Create account' }));
    await waitFor(() => {
      expect(named('launcher_account_open', calls)[0]?.args).toEqual({
        screen: 'register',
        title: 'Create launcher account',
      });
    });
  });

  it('opens Skins and the friends sheet', () => {
    let opened = 0;
    const stop = onShowFriends(() => {
      opened += 1;
    });
    let skins = 0;
    mockIPC(() => null);
    render(
      <AccountView
        snapshot={snapshotWith(players)}
        onOpenSkins={() => {
          skins += 1;
        }}
      />,
    );
    expect(within(card()).queryByText('Email confirmed')).toBeNull();
    fireEvent.click(within(card()).getByRole('button', { name: 'Friends' }));
    fireEvent.click(within(card()).getByRole('button', { name: 'Skin and cape' }));
    stop();
    expect(opened).toBe(1);
    expect(skins).toBe(1);
  });

  it('changes the nick and says why one is refused', async () => {
    const { calls } = setup(players, {}, { launcher_account_set_nick: 'nick_taken' });
    choose('More: Fenek account', 'Change nick');
    const input = screen.getByRole('textbox', { name: 'Nick' });
    expect(input).toHaveValue('Steve_2');
    expect(input).toHaveFocus();
    fireEvent.change(input, { target: { value: 'Earned' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('This nick is already taken.')).toBeVisible();
    expect(named('launcher_account_set_nick', calls)[0]?.args).toEqual({ nick: 'Earned' });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByRole('textbox', { name: 'Nick' })).toBeNull();
  });

  it('opens the nick form from its row in the table too', () => {
    setup(players);
    choose('More actions: Steve_2', 'Change nick');
    expect(within(card()).getByRole('textbox', { name: 'Nick' })).toHaveFocus();
  });

  it('confirms the email: checks again on request and sends the letter again', async () => {
    const { calls } = setup(
      { ...players, launcherAccount: launcher({ emailVerified: false }) },
      {},
      { launcher_account_recheck: true },
    );
    expect(within(card()).getByText('Email not confirmed yet')).toBeVisible();
    fireEvent.click(within(card()).getByRole('button', { name: 'I’ve confirmed it' }));
    expect(
      await screen.findByText(/Email confirmed\. You can now add friends and chat/),
    ).toBeVisible();
    fireEvent.click(within(card()).getByRole('button', { name: 'Resend email' }));
    await waitFor(() => {
      expect(named('launcher_account_resend_confirmation', calls)).toHaveLength(1);
    });
  });

  it('says a letter came back and offers to fix the address instead of sending again', async () => {
    mockIPC((cmd) => {
      if (cmd === 'launcher_account_email')
        return { email: 'stve@gmaii.test', bounced: true, full: false, late: false };
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    render(
      <AccountView
        snapshot={snapshotWith({ ...players, launcherAccount: launcher({ emailVerified: false }) })}
      />,
    );
    expect(await within(card()).findByText('email didn’t arrive')).toBeVisible();
    expect(within(card()).getByText(/The email came back/)).toBeVisible();
    expect(within(card()).getByRole('button', { name: 'Fix email' })).toHaveClass(/primary/);
    expect(within(card()).getByRole('button', { name: 'I’ve confirmed it' })).toBeVisible();
    expect(within(card()).queryByRole('button', { name: 'Resend email' })).toBeNull();
    fireEvent.click(within(card()).getByRole('button', { name: 'Fix email' }));
    expect(screen.getByRole('dialog', { name: 'Fix your email' })).toBeVisible();
  });

  it('shows no other account’s address when its own cannot be read', async () => {
    let email: unknown = { email: 'first@example.test', bounced: true, full: false, late: false };
    mockIPC((cmd) => {
      if (cmd === 'launcher_account_email') {
        if (email === null) throw new Error('network');
        return email;
      }
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    const view = (id: string) => (
      <AccountView
        snapshot={snapshotWith({
          ...players,
          launcherAccount: launcher({ id, emailVerified: false }),
        })}
      />
    );
    const { rerender } = render(view('a'));
    expect(await within(card()).findByText('first@example.test')).toBeVisible();
    email = null;
    rerender(view('b'));
    expect(within(card()).queryByText('first@example.test')).toBeNull();
    expect(within(card()).queryByText('email didn’t arrive')).toBeNull();
    expect(within(card()).getByRole('button', { name: 'Resend email' })).toBeVisible();
  });

  it('forgets what it said of one account once another signs in', async () => {
    mockIPC((cmd) => {
      if (cmd === 'launcher_account_email')
        return { email: 'first@example.test', bounced: true, full: false, late: false };
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    const view = (id: string) => (
      <AccountView
        snapshot={snapshotWith({
          ...players,
          launcherAccount: launcher({ id, emailVerified: id === 'b' }),
        })}
      />
    );
    const { rerender } = render(view('a'));
    expect(await within(card()).findByText('first@example.test')).toBeVisible();
    fireEvent.click(within(card()).getByRole('button', { name: 'Fix email' }));
    const dialog = screen.getByRole('dialog', { name: 'Fix your email' });
    fireEvent.change(within(dialog).getByRole('textbox'), {
      target: { value: 'right@example.test' },
    });
    fireEvent.click(
      within(dialog).getByRole('button', { name: strings.accounts.launcherEmailSave }),
    );
    expect(await within(card()).findByText(/right@example\.test/)).toBeVisible();
    rerender(view('b'));
    expect(within(card()).queryByText(/right@example\.test/)).toBeNull();
  });

  it('says that letters are slow and offers no other one', async () => {
    mockIPC((cmd) => {
      if (cmd === 'launcher_account_email')
        return { email: 'steve@example.test', bounced: false, full: false, late: true };
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    render(
      <AccountView
        snapshot={snapshotWith({ ...players, launcherAccount: launcher({ emailVerified: false }) })}
      />,
    );
    expect(await within(card()).findByText(/taking longer than usual/)).toBeVisible();
    expect(within(card()).queryByRole('button', { name: 'Resend email' })).toBeNull();
    expect(within(card()).getByRole('button', { name: 'I’ve confirmed it' })).toBeVisible();
    expect(within(card()).getByRole('button', { name: 'Fix email' })).toBeVisible();
  });

  it('says the mailbox is full and offers to send again, and is back to waiting after it', async () => {
    let full = true;
    mockIPC((cmd) => {
      if (cmd === 'launcher_account_email')
        return { email: 'steve@example.test', bounced: false, full, late: false };
      if (cmd === 'launcher_account_resend_confirmation') full = false;
      if (cmd === 'skins_microsoft_heads') return {};
      return null;
    });
    render(
      <AccountView
        snapshot={snapshotWith({ ...players, launcherAccount: launcher({ emailVerified: false }) })}
      />,
    );
    expect(await within(card()).findByText('mailbox is full')).toBeVisible();
    expect(within(card()).getByText(/your mailbox is full/)).toBeVisible();
    const buttons = within(card())
      .getAllByRole('button')
      .map((b) => b.textContent);
    expect(buttons.indexOf('Resend email')).toBeLessThan(buttons.indexOf('I’ve confirmed it'));
    const resend = within(card()).getByRole('button', { name: 'Resend email' });
    expect(resend).toHaveClass(/primary/);
    expect(within(card()).getByRole('button', { name: 'Fix email' })).toBeVisible();
    fireEvent.click(resend);
    expect(await within(card()).findByText('not confirmed yet')).toBeVisible();
    expect(within(card()).queryByText('mailbox is full')).toBeNull();
    expect(within(card()).getByRole('button', { name: 'I’ve confirmed it' })).toHaveClass(
      /primary/,
    );
  });

  describe('fixing a wrong email', () => {
    /** The card of an account not confirmed yet; `answers` are what the service says to
     * each new address, in turn. */
    function fixing(answers: (string | null)[]) {
      const calls: Calls = [];
      mockIPC((cmd, args) => {
        calls.push({ cmd, args });
        if (cmd === 'launcher_account_email')
          return { email: 'stve@exmaple.test', bounced: false, full: false };
        if (cmd === 'launcher_account_set_email') return answers.shift() ?? null;
        if (cmd === 'skins_microsoft_heads') return {};
        return null;
      });
      render(
        <AccountView
          snapshot={snapshotWith({
            ...players,
            launcherAccount: launcher({ emailVerified: false }),
          })}
        />,
      );
      fireEvent.click(within(card()).getByRole('button', { name: 'Fix email' }));
      return calls;
    }

    const dialog = () => screen.getByRole('dialog', { name: 'Fix your email' });

    it('puts the right address in without the password, and says where the link went', async () => {
      const calls = fixing([null]);
      expect(await within(dialog()).findByText(/stve@exmaple\.test/)).toBeVisible();
      const field = within(dialog()).getByRole('textbox', { name: 'New email' });
      expect(field).toHaveFocus();
      expect(within(dialog()).queryByLabelText(/password/i)).toBeNull();
      fireEvent.change(field, { target: { value: '  steve@example.com ' } });
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      expect(
        await within(card()).findByText(/We've sent a link to .*steve@example\.com/),
      ).toBeVisible();
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(named('launcher_account_set_email', calls).map((c) => c.args)).toEqual([
        { email: 'steve@example.com', password: '' },
      ]);
    });

    it('asks for the password when the service wants it, then sends it too', async () => {
      const calls = fixing(['password_needed', 'wrong_password', null]);
      const field = within(dialog()).getByRole('textbox', { name: 'New email' });
      fireEvent.change(field, { target: { value: 'steve@example.com' } });
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      const password = await within(dialog()).findByLabelText('Your launcher account password');
      expect(
        within(dialog()).getByText('Enter your account password to change your email.'),
      ).toBeVisible();
      await waitFor(() => {
        expect(password).toHaveFocus();
      });
      // Nothing goes without the password once it is asked for.
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      expect(named('launcher_account_set_email', calls)).toHaveLength(1);
      fireEvent.change(password, { target: { value: 'wrong' } });
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      expect(
        await within(dialog()).findByText('That password isn’t right. Check it and try again.'),
      ).toBeVisible();
      expect(password).toHaveValue('');
      fireEvent.change(password, { target: { value: 'right one' } });
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      expect(await within(card()).findByText(/We've sent a link to/)).toBeVisible();
      expect(named('launcher_account_set_email', calls).map((c) => c.args)).toEqual([
        { email: 'steve@example.com', password: '' },
        { email: 'steve@example.com', password: 'wrong' },
        { email: 'steve@example.com', password: 'right one' },
      ]);
    });

    it('says when the address is taken, and Cancel changes nothing', async () => {
      const calls = fixing(['email_taken']);
      const field = within(dialog()).getByRole('textbox', { name: 'New email' });
      fireEvent.change(field, { target: { value: 'alex@example.com' } });
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      expect(
        await within(dialog()).findByText('That email is already used by another account.'),
      ).toBeVisible();
      expect(field).toHaveAttribute('aria-invalid', 'true');
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Cancel' }));
      expect(screen.queryByRole('dialog')).toBeNull();
      expect(within(card()).queryByText(/We've sent a link/)).toBeNull();
      expect(named('launcher_account_set_email', calls)).toHaveLength(1);
    });

    it("is in the card's ⋯ on a phone, where the card keeps two buttons", () => {
      const agent = vi.spyOn(window.navigator, 'userAgent', 'get');
      agent.mockReturnValue('Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36');
      try {
        mockIPC((cmd) =>
          cmd === 'launcher_account_email'
            ? { email: 'stve@exmaple.test', bounced: false, full: false }
            : null,
        );
        render(
          <AccountView
            snapshot={snapshotWith({
              ...players,
              launcherAccount: launcher({ emailVerified: false }),
            })}
          />,
        );
        expect(within(card()).queryByRole('button', { name: 'Fix email' })).toBeNull();
        choose('More: Fenek account', 'Fix email', card());
        expect(dialog()).toBeVisible();
      } finally {
        agent.mockRestore();
      }
    });

    it('sends nothing for an empty field', () => {
      const calls = fixing([]);
      fireEvent.change(within(dialog()).getByRole('textbox', { name: 'New email' }), {
        target: { value: '   ' },
      });
      fireEvent.click(within(dialog()).getByRole('button', { name: 'Save' }));
      expect(named('launcher_account_set_email', calls)).toHaveLength(0);
    });
  });

  it('saves my data, signs out and deletes the account only on its own page', async () => {
    const { calls } = setup(players, {}, { launcher_account_export: 'launcher-account.json' });
    choose('More: Fenek account', 'Download my data');
    expect(await screen.findByText('Saved as launcher-account.json.')).toBeVisible();
    choose('More: Fenek account', 'Delete account…');
    await waitFor(() => {
      expect(named('launcher_account_open', calls)[0]?.args).toEqual({
        screen: 'delete',
        title: 'Delete launcher account',
      });
    });
    choose('More: Fenek account', 'Sign out');
    // Where the player is: a school or shared computer forgets this device too.
    const dialog = await screen.findByRole('dialog', { name: 'Sign out of Steve_2?' });
    expect(within(dialog).getByRole('radio', { name: /My computer/ })).toBeChecked();
    fireEvent.click(within(dialog).getByRole('radio', { name: /School or shared/ }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Sign out' }));
    await waitFor(() => {
      expect(named('launcher_account_sign_out', calls).map((c) => c.args)).toEqual([
        { forget: true },
      ]);
    });
  });

  it('says when the export could not be saved', async () => {
    setup(players, {}, { launcher_account_export: new Error('not_saved') });
    choose('More: Fenek account', 'Download my data');
    expect(
      await screen.findByText('Couldn’t save the file there. Choose another location.'),
    ).toBeVisible();
  });

  it('asks to sign in again when the saved sign-in ended', async () => {
    const { calls } = setup({
      ...players,
      launcherAccount: launcher({ needsSignIn: true, problem: 'sign_in_again' }),
    });
    expect(within(card()).getByText('You’ve been signed out. Please sign in again.')).toBeVisible();
    fireEvent.click(within(card()).getByRole('button', { name: 'Sign in again' }));
    await waitFor(() => {
      expect(named('launcher_account_open', calls)[0]?.args).toMatchObject({ screen: 'login' });
    });
    fireEvent.click(within(card()).getByRole('button', { name: 'More: Fenek account' }));
    expect(screen.queryByRole('menuitem', { name: /^Change nick/ })).toBeNull();
  });

  it('can be chosen in Play as', async () => {
    const calls: Calls = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });
    const base = snapshotFixture();
    const instance = {
      ...(base.instances[0] ?? ({} as never)),
      id: '00000000-0000-4000-8000-000000000001',
      profile: null,
    };
    render(
      <PlayAs instance={instance} account={{ ...base.account, launcherAccount: launcher() }} />,
    );
    fireEvent.click(screen.getByRole('combobox', { name: 'Play as' }));
    fireEvent.click(screen.getByRole('option', { name: 'Steve_2 (Fenek account)' }));
    await waitFor(() => {
      expect(payloads('set_instance_profile', calls)).toEqual([
        {
          instanceId: '00000000-0000-4000-8000-000000000001',
          profile: { kind: 'launcher', id: 'acc-1' },
        },
      ]);
    });
  });
});

describe('Accounts: between the two layouts', () => {
  it('hands the focus to the title when the first player is added', async () => {
    const { rerender } = setup({});
    fireEvent.change(screen.getByRole('textbox', { name: 'Player name' }), {
      target: { value: 'Alex' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await act(async () => {
      await Promise.resolve();
    });
    (document.activeElement as HTMLElement | null)?.blur();
    rerender(
      <AccountView snapshot={snapshotWith({ notokenProfiles: [{ id: 'p-1', name: 'Alex' }] })} />,
    );
    expect(screen.getByRole('heading', { name: 'Accounts', level: 2 })).toHaveFocus();
  });
});

describe('Accounts: variant 1 blocks', () => {
  it('shows what each way gives beside how to run the game on the first open', () => {
    setup({});
    const table = screen.getByRole('table');
    expect(within(table).getByRole('columnheader', { name: 'Fenek account' })).toBeVisible();
    expect(within(table).getByRole('rowheader', { name: 'Worlds with friends' })).toBeVisible();
    expect(screen.getByRole('heading', { name: 'What you get with each' })).toBeVisible();
  });

  it('gives a new account a start instead of an empty friends column', () => {
    let opened = 0;
    const stop = onShowFriends(() => {
      opened += 1;
    });
    setup(players);
    const online = screen.getByRole('region', { name: 'Online now' });
    expect(within(online).getByText('No friends yet')).toBeVisible();
    fireEvent.click(within(online).getByRole('button', { name: 'Add a friend' }));
    stop();
    expect(opened).toBe(1);
  });

  it('chooses who plays an installation right on the screen', async () => {
    const survival = instanceFixture();
    const { calls } = setup(players, { instances: [survival] });
    const panel = screen.getByRole('region', { name: 'Who plays in each installation' });
    expect(within(panel).getByText('Default:')).toBeVisible();
    // By keys: the list opens on the default, the arrows go down to the last, Enter takes it.
    const list = within(panel).getByRole('combobox', { name: 'Player for Survival' });
    fireEvent.keyDown(list, { key: 'ArrowDown' });
    expect(list).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getAllByRole('option').map((o) => o.getAttribute('aria-label'))).toEqual([
      'Default: Steve_Test (Microsoft)',
      'Steve_2 (Fenek account)',
      'Tester',
    ]);
    fireEvent.keyDown(list, { key: 'End' });
    expect(list).toHaveAttribute('aria-activedescendant', screen.getAllByRole('option')[2]?.id);
    fireEvent.keyDown(list, { key: 'Enter' });
    expect(list).toHaveAttribute('aria-expanded', 'false');
    await waitFor(() => {
      expect(payloads('set_instance_profile', calls)).toEqual([
        { instanceId: survival.id, profile: { kind: 'notoken', id: 'nt-1' } },
      ]);
    });
  });
});

describe('Accounts: sign-in from a phone', () => {
  const phone = {
    operationId: 'op-p',
    userCode: 'WXYZ-2345',
    verificationUri: 'https://www.microsoft.com/link',
    qrTarget: 'https://www.microsoft.com/link?otc=WXYZ-2345',
    qr: { size: 37, path: 'M4 4h7v1h-7z' },
    expiresAt: new Date(Date.now() + 15 * 60_000).toISOString(),
  };

  it('shows the QR, the code and the warning, and cancels on close', async () => {
    const { calls, rerender, snapshot } = setup(players, {}, { begin_phone_login: phone });
    choose('Add player', 'Microsoft from your phone');
    const dialog = await screen.findByRole('dialog', { name: 'Sign in from your phone' });
    await within(dialog).findByText('WXYZ-2345');
    const qr = within(dialog).getByRole('img', { name: 'QR code for signing in to Microsoft' });
    expect(qr.querySelector('path')).toHaveAttribute('d', 'M4 4h7v1h-7z');
    expect(within(dialog).getByText(/Or open www.microsoft.com\/link/)).toBeVisible();
    expect(within(dialog).getByText(/Only enter the code yourself, on/)).toBeVisible();
    expect(within(dialog).getByText(/Code expires in 1[45]:\d\d/)).toBeVisible();
    // The code is not offered anywhere else: no copy or share.
    expect(within(dialog).queryByRole('button', { name: /copy|share/i })).toBeNull();
    expect(payloads('begin_phone_login', calls)).toEqual([{}]);

    rerender(
      <AccountView
        snapshot={{
          ...snapshot,
          account: { ...snapshot.account, loginOperationId: 'op-p', loginState: 'signing_in' },
        }}
      />,
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(payloads('cancel_login', calls)).toEqual([{ operationId: 'op-p' }]);
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('closes by itself once the account is added, and offers a new code after a refusal', async () => {
    const { calls, rerender, snapshot } = setup(players, {}, { begin_phone_login: phone });
    choose('Add player', 'Microsoft from your phone');
    const dialog = await screen.findByRole('dialog');
    await within(dialog).findByText('WXYZ-2345');
    const running = {
      ...snapshot.account,
      loginOperationId: 'op-p',
      loginState: 'signing_in' as const,
    };
    rerender(<AccountView snapshot={{ ...snapshot, account: running }} />);
    // Declined on the phone while the attempt lives on: a new code.
    const declined: LauncherError = {
      code: 'AUTH_CANCELLED',
      message: 'Sign-in was declined on the other device.',
      retryable: false,
      diagnosticId: 'd-1',
    };
    rerender(
      <AccountView
        snapshot={{ ...snapshot, account: { ...running, loginPhoneError: declined } }}
      />,
    );
    expect(within(dialog).getByText('Sign-in was cancelled on the phone')).toBeVisible();
    // The dead code goes with it.
    expect(within(dialog).queryByText('WXYZ-2345')).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'New code' }));
    await waitFor(() => {
      expect(named('begin_phone_login', calls)).toHaveLength(2);
    });
    rerender(<AccountView snapshot={{ ...snapshot, account: running }} />);
    await within(dialog).findByText('WXYZ-2345');
    // Signed in: the attempt ends with no error and the window goes.
    rerender(<AccountView snapshot={snapshot} />);
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(named('cancel_login', calls)).toHaveLength(0);
  });

  it('is offered beside a waiting browser and on a browser failure', () => {
    setup({ ...players, loginOperationId: 'op-7', loginState: 'signing_in' });
    expect(screen.getByRole('button', { name: 'From the phone' })).toBeVisible();
  });

  it('is offered when the browser sign-in timed out', () => {
    setup({
      ...players,
      loginState: 'signed_out',
      loginError: {
        code: 'AUTH_TIMEOUT',
        message: 'Sign-in was not completed in time. Start sign-in again.',
        retryable: false,
        diagnosticId: 'd-2',
      },
    });
    expect(screen.getByRole('button', { name: 'Sign in from your phone' })).toBeVisible();
  });

  it('keeps the code window when the first sign-in ends, and says why in it', async () => {
    const { calls, rerender, snapshot } = setup({}, {}, { begin_phone_login: phone });
    fireEvent.click(
      within(screen.getByRole('region', { name: 'How to run the game' })).getByRole('button', {
        name: 'From the phone',
      }),
    );
    const dialog = await screen.findByRole('dialog');
    await within(dialog).findByText('WXYZ-2345');
    const running = { loginOperationId: 'op-p', loginState: 'signing_in' as const };
    rerender(
      <AccountView snapshot={{ ...snapshot, account: { ...snapshot.account, ...running } }} />,
    );
    const loginError = refusal('NO_GAME_ACCESS', 'This account does not own Minecraft.');
    rerender(
      <AccountView snapshot={{ ...snapshot, account: { ...snapshot.account, loginError } }} />,
    );
    const now = screen.getByRole('dialog');
    expect(within(now).getByText(strings.welcome.noGameTitle)).toBeVisible();
    expect(named('begin_phone_login', calls)).toHaveLength(1);
    fireEvent.click(within(now).getByRole('button', { name: 'Use a different account' }));
    await waitFor(() => {
      expect(named('begin_phone_login', calls)).toHaveLength(2);
    });
  });

  it('offers another try when no code came', async () => {
    const { calls } = setup(players, {}, { begin_phone_login: new Error('no network') });
    choose('Add player', 'Microsoft from your phone');
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Couldn’t get a code')).toBeVisible();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(named('begin_phone_login', calls)).toHaveLength(2);
    });
  });
});

function refusal(code: LauncherError['code'], message: string): LauncherError {
  return { code, message, retryable: false, diagnosticId: 'd-9' };
}

describe('Accounts: what gets past a refused sign-in', () => {
  const child =
    'This child account must be added to a Microsoft family, or a parent must allow online play.';
  const terms =
    'This account hasn’t accepted the Xbox terms yet. Sign in at xbox.com to accept them.';

  it('leads an account without the game to the shop, another account or a nick', async () => {
    const { calls } = setup({
      ...players,
      loginError: refusal('NO_GAME_ACCESS', 'This account does not own Minecraft.'),
    });
    expect(screen.getByText(strings.welcome.noGameTitle)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Buy the game' }));
    fireEvent.click(screen.getByRole('button', { name: 'Use a different account' }));
    await waitFor(() => {
      expect(named('open_external', calls).map((c) => c.args)).toEqual([{ link: 'buy_minecraft' }]);
      expect(named('begin_login', calls)).toHaveLength(1);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Play with a nick' }));
    expect(screen.getByRole('textbox')).toHaveFocus();
  });

  it.each([
    [child, 'This is a child account', 'Family settings', 'family_settings'],
    [terms, 'You still need to accept the Xbox terms', 'Open xbox.com', 'xbox_profile'],
  ])('opens the page that lifts "%s"', async (message, title, button, link) => {
    const { calls } = setup({ loginError: refusal('AUTH_ACCOUNT_RESTRICTED', message) });
    expect(screen.getByText(title)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: button }));
    await waitFor(() => {
      expect(named('open_external', calls).map((c) => c.args)).toEqual([{ link }]);
    });
  });

  it('says over the screen, once, what is wrong with the default account', async () => {
    const { calls } = setup({ ...players, accounts: [microsoft({ state: 'reauth_required' })] });
    expect(screen.getByText('Sign in to Steve_Test again')).toBeVisible();
    expect(within(row('Steve_Test')).queryByRole('button', { name: 'Sign in again' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Sign in again' }));
    await waitFor(() => {
      expect(named('begin_login', calls)).toHaveLength(1);
    });
  });

  it('offers the game or another account when the default one lost it', () => {
    setup({ ...players, accounts: [microsoft({ state: 'no_access' })] });
    expect(screen.getByText('Steve_Test doesn’t have the game anymore')).toBeVisible();
    for (const name of ['Use a different account', 'Buy the game', 'Check again'])
      expect(screen.getAllByRole('button', { name })).toHaveLength(1);
  });

  it.each([
    ['profile_setup_required', 'Open Xbox account', 'xbox_profile'],
    ['app_not_approved', 'Minecraft help', 'minecraft_help'],
  ] as const)('leads the default account out of %s', async (state, name, link) => {
    const { calls } = setup({ ...players, accounts: [microsoft({ state })] });
    expect(screen.getAllByRole('button', { name: 'Check again' })).toHaveLength(1);
    // The first one stands in the notice over the screen; the help panel has its own below.
    fireEvent.click(screen.getAllByRole('button', { name })[0] as HTMLElement);
    await waitFor(() => {
      expect(named('open_external', calls).map((c) => c.args)).toEqual([{ link }]);
    });
  });

  it('says over the screen that only an Xbox profile is left', async () => {
    const { calls } = setup({ ...players, nickSetup: 'xbox' });
    expect(screen.getByText('One thing left: an Xbox profile')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: strings.accounts.nick.xboxButton }));
    await waitFor(() => {
      expect(named('open_external', calls).map((c) => c.args)).toEqual([{ link: 'xbox_profile' }]);
    });
  });
});

describe('Accounts: the launcher account from a phone', () => {
  const code = {
    operationId: 'op-l',
    userCode: 'BCDF-GH26',
    verificationUri: 'https://oauth.lapi.sh/link',
    qr: { size: 33, path: 'M4 4h7v1h-7z' },
    expiresAt: new Date(Date.now() + 10 * 60_000).toISOString(),
  };
  const signedOut = launcher({ id: null, nick: null, emailVerified: false });
  const pitch = { ...players, launcherAccount: signedOut };

  it('shows our link page and the code, and stops the sign-in on close', async () => {
    const { calls, rerender, snapshot } = setup(pitch, {}, { launcher_account_phone_begin: code });
    fireEvent.click(screen.getByRole('button', { name: 'From the phone' }));
    const dialog = await screen.findByRole('dialog', { name: 'Launcher account from your phone' });
    await within(dialog).findByText('BCDF-GH26');
    expect(
      within(dialog).getByRole('img', { name: 'QR code for signing in to the launcher account' }),
    ).toBeVisible();
    expect(within(dialog).getByText(/Or open oauth.lapi.sh\/link/)).toBeVisible();
    expect(within(dialog).getByText(/Sign in with your launcher/)).toBeVisible();
    expect(within(dialog).getByText(/Only enter the code yourself, on/)).toBeVisible();
    expect(named('launcher_account_phone_begin', calls)).toHaveLength(1);

    rerender(
      <AccountView
        snapshot={{
          ...snapshot,
          account: {
            ...snapshot.account,
            launcherAccount: { ...signedOut, phoneOperationId: 'op-l' },
          },
        }}
      />,
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => {
      expect(named('launcher_account_phone_cancel', calls).map((c) => c.args)).toEqual([
        { operationId: 'op-l' },
      ]);
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('closes once signed in, and says when the phone refused', async () => {
    const { rerender, snapshot } = setup(pitch, {}, { launcher_account_phone_begin: code });
    const show = (view: LauncherAccountView) => {
      rerender(
        <AccountView
          snapshot={{ ...snapshot, account: { ...snapshot.account, launcherAccount: view } }}
        />,
      );
    };
    fireEvent.click(screen.getByRole('button', { name: 'From the phone' }));
    const dialog = await screen.findByRole('dialog', { name: 'Launcher account from your phone' });
    await within(dialog).findByText('BCDF-GH26');
    show({ ...signedOut, phoneOperationId: 'op-l' });
    show({ ...signedOut, problem: 'declined' });
    expect(within(dialog).getByText('The sign-in was declined on your phone.')).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'New code' })).toBeVisible();

    fireEvent.click(within(dialog).getByRole('button', { name: 'New code' }));
    await within(dialog).findByText('BCDF-GH26');
    show({ ...signedOut, phoneOperationId: 'op-l' });
    show(launcher());
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
  });

  it('says what went wrong when no code came', async () => {
    setup(pitch, {}, { launcher_account_phone_begin: new Error('network') });
    fireEvent.click(screen.getByRole('button', { name: 'From the phone' }));
    const dialog = await screen.findByRole('dialog', { name: 'Launcher account from your phone' });
    expect(await within(dialog).findByText(/Can't reach our account server. Check/)).toBeVisible();
  });
});

describe('every refusal of the launcher account', () => {
  it.each(LAUNCHER_ACCOUNT_PROBLEMS)('says it in its own words: %s', (problem) => {
    setup({ launcherAccount: launcher({ id: null, nick: null, problem }) });
    expect(screen.getAllByText(strings.accounts.launcherProblems[problem])[0]).toBeInTheDocument();
  });
});
