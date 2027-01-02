import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import type { AppInfo, AppSnapshot, InstanceSummary, MutationRequest } from '../lib/contracts';
import { accountFixture, appInfoFixture, instanceFixture, snapshotFixture } from '../test/fixtures';
import { setLanguage } from '../lib/strings';
import { SIDEWAYS } from '../lib/phoneScreen';
import { App } from './App';
import { openCrashSheet } from '../features/instances/crashSheetOpen';
import { openBigScreen } from '../features/gamepad/bigscreen/request';
import { setPadMode } from '../features/gamepad/mode/padMode';
import { openReview } from '../features/reviews/openReview';

// Test-only fake backend. Production code always talks to the real Rust core.
function fakeBackend(
  initial: AppSnapshot,
  info: AppInfo = appInfoFixture,
  overrides: Record<string, () => unknown> = {},
) {
  let snapshot = initial;
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args });
      const override = overrides[cmd];
      if (override !== undefined) return override();
      switch (cmd) {
        case 'get_app_snapshot':
          return snapshot;
        case 'list_supported_versions':
          return {
            versions: ['26.3', '1.21.1'].map((id) => ({
              id,
              versionType: 'release',
              releaseTime: null,
              availability: 'available',
            })),
            fetchedAt: null,
            stale: false,
            error: null,
            latestRelease: '26.3',
            latestSnapshot: null,
          };
        case 'get_app_info':
          return info;
        case 'get_data_location':
          return {
            mode: 'default',
            path: '/home/test/.local/share/launcher',
            defaultPath: '/home/test/.local/share/launcher',
            portablePath: '/opt/launcher/launcher-data',
            pendingPath: null,
            pendingReused: false,
            defaultForJava: false,
          };
        case 'create_instance': {
          const { request } = args as {
            request: MutationRequest<{ displayName: string; versionId: string }>;
          };
          const created: InstanceSummary = instanceFixture({
            id: '11111111-2222-4333-8444-555555555555',
            displayName: request.payload.displayName.trim(),
            versionId: request.payload.versionId,
          });
          snapshot = {
            ...snapshot,
            revision: snapshot.revision + 2,
            instances: [...snapshot.instances, created],
            settings: { ...snapshot.settings, selectedInstanceId: created.id },
          };
          return created;
        }
        case 'update_instance_settings':
          // The Rust core rejects with a plain error envelope, not an Error instance.
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw {
            code: 'INVALID_INPUT',
            message: 'On this computer, maximum memory must be between 1024 and 13108 MiB.',
            template: 'On this computer, maximum memory must be between {min} and {max} MiB.',
            params: { min: 1024, max: 13108 },
            retryable: false,
            diagnosticId: 'diag-1',
          };
        case 'feed_marks':
          return { hidden: [], favorite: [] };
        case 'feed_favorites':
          return { videos: [], streams: [] };
        case 'feed_watched':
        case 'feed_mod_updates':
          return [];
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  return calls;
}

/** The More menu button, whatever screen it names. */
function moreButton() {
  return screen.getByRole('button', { name: /^More(: |$)/ });
}

/** Opens the More menu with a click and chooses `name`. */
function chooseFromMore(name: string) {
  fireEvent.click(moreButton());
  fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name }));
}

/** The element keys go to. */
function focused(): Element {
  const element = document.activeElement;
  if (element === null) throw new Error('Nothing has focus.');
  return element;
}

function settingsWith(settings: Partial<AppSnapshot['settings']>) {
  return { ...snapshotFixture().settings, ...settings };
}

describe('App', () => {
  // A catalog's first import goes through Vite, slow on a busy machine. Warmed here, the
  // App still loads it itself: an import alone does not switch the language.
  beforeAll(async () => {
    await import('../locales/messages/ru.json');
  });

  afterEach(() => {
    setLanguage('en');
  });

  // The file's first test draws the whole interface twice, in two languages: about a second alone, several on a loaded machine.
  it('shows the interface and core errors in the chosen language', async () => {
    const instance = instanceFixture();
    fakeBackend(
      snapshotFixture({
        instances: [instance],
        settings: {
          ...snapshotFixture().settings,
          language: 'ru',
          selectedInstanceId: instance.id,
        },
      }),
    );
    render(<App />);
    expect(
      await screen.findByRole('button', { name: 'Настройки' }, { timeout: 5000 }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Настройки установки' }));
    fireEvent.change(await screen.findByRole('slider', { name: 'Память' }), {
      target: { value: '2048' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Сохранить' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'На этом компьютере максимальный объём памяти должен быть от 1024 до 13108 МиБ.',
    );
  }, 15_000);

  it('puts our Discord server in the rail while it is open, never under parental control', async () => {
    const instance = instanceFixture();
    const base = snapshotFixture({
      instances: [instance],
      settings: { ...snapshotFixture().settings, selectedInstanceId: instance.id },
    });
    const calls = fakeBackend({ ...base, discordCommunity: true });
    const { unmount } = render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: /^Discord/ }, { timeout: 5000 }));
    await waitFor(() => {
      expect(calls).toContainEqual({ cmd: 'open_external', args: { link: 'discord' } });
    });
    unmount();
    fakeBackend({ ...base, discordCommunity: true, parental: { ...base.parental, on: true } });
    render(<App />);
    expect(
      await screen.findByRole('button', { name: 'Settings' }, { timeout: 5000 }),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: /^Discord/ })).toBeNull();
  });

  it('greets a first start with the welcome instead of the launcher', async () => {
    fakeBackend(
      snapshotFixture({
        account: accountFixture(),
        settings: settingsWith({
          onboarding: { welcomeDone: false, checklist: false, done: [], hintsSeen: [] },
        }),
      }),
    );
    render(<App />);
    expect(await screen.findByRole('heading', { name: 'What’s your in-game nick?' })).toBeVisible();
    expect(screen.queryByRole('navigation')).toBeNull();
  });

  it('opens a review over the welcome and comes back to it as it was', async () => {
    fakeBackend(
      snapshotFixture({
        account: accountFixture(),
        settings: settingsWith({
          onboarding: { welcomeDone: false, checklist: false, done: [], hintsSeen: [] },
        }),
      }),
    );
    render(<App />);
    const heading = await screen.findByRole('heading', { name: 'What’s your in-game nick?' });
    act(() => {
      openReview({ kind: 'bug', category: 'accounts', diagnosticId: 'd-1', logs: true });
    });
    expect(await screen.findByRole('heading', { name: 'Leave a review' })).toBeVisible();
    expect(heading).not.toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(screen.queryByRole('heading', { name: 'Leave a review' })).toBeNull();
    expect(heading).toBeVisible();
  });

  it('shows Where to start above the feed after the welcome', async () => {
    fakeBackend(
      snapshotFixture({
        settings: settingsWith({
          startView: 'feed',
          onboarding: { welcomeDone: true, checklist: true, done: [], hintsSeen: [] },
        }),
      }),
    );
    render(<App />);
    expect(await screen.findByRole('region', { name: 'Where to start' })).toBeVisible();
  });

  it('says when it is offline and checks again on request', async () => {
    const calls = fakeBackend(snapshotFixture({ network: 'offline' }));
    render(<App />);
    expect(await screen.findByText('Offline')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: /Check again/ }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'check_network')).toBe(true);
    });
  });

  it('checks the internet when the system says a network came or went', async () => {
    const calls = fakeBackend(snapshotFixture());
    render(<App />);
    const checks = () => calls.filter((c) => c.cmd === 'check_network').length;
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'get_app_snapshot')).toBe(true);
    });
    expect(checks()).toBe(0);
    fireEvent(window, new Event('offline'));
    fireEvent(window, new Event('online'));
    await waitFor(() => {
      expect(checks()).toBe(2);
    });
  });

  it('saves the language chosen in settings', async () => {
    const calls = fakeBackend(snapshotFixture());
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Settings' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Language' }));
    const picker = screen.getByRole('radiogroup', { name: 'Interface language' });
    expect(within(picker).getByRole('radio', { name: /^English/ })).toBeChecked();
    expect(within(picker).getByRole('radio', { name: /^العربية/ })).toBeInTheDocument();
    fireEvent.click(within(picker).getByRole('radio', { name: /^Русский/ }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { language: 'ru' } },
      });
    });
  });

  it('tells the core which tab opened, as its word only', async () => {
    const calls = fakeBackend(snapshotFixture({ account: accountFixture() }));
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Settings' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'stats_tab').map((c) => c.args)).toContainEqual({
        view: 'settings',
      });
    });
    for (const call of calls.filter((c) => c.cmd === 'stats_tab')) {
      expect(Object.keys(call.args as object)).toEqual(['view']);
    }
  });

  it('marks a debug build running with the test profile', async () => {
    fakeBackend(snapshotFixture(), { ...appInfoFixture, testProfile: 'TestPlayer' });
    render(<App />);
    expect(await screen.findByText('Test profile TestPlayer · demo mode')).toBeVisible();
    expect(screen.getByText('Development build')).toBeVisible();
  });

  it('labels only development builds', async () => {
    fakeBackend(snapshotFixture(), { ...appInfoFixture, buildProfile: 'release' });
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    chooseFromMore('About');
    // The About view shows the same core info once it has loaded.
    expect(await screen.findByText('Release')).toBeVisible();
    expect(screen.getByText('Version 0.1.0, release build')).toBeVisible();
    expect(screen.queryByText('Development build')).toBeNull();
  });

  it('shows no test profile mark normally', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    expect(await screen.findByText('Development build')).toBeVisible();
    expect(screen.queryByText(/Test profile/)).toBeNull();
  });

  it('shows the empty state and the account status', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    expect(screen.getByRole('heading', { level: 1, name: 'Fenek Launcher' })).toBeVisible();
    expect(await screen.findByRole('heading', { name: 'What do you want to play?' })).toBeVisible();
    expect(screen.getByText('Tester')).toBeVisible();
    // Without an installation, Play is on the latest release: on the screen and in the
    // launch bar, which makes the installation on the first start.
    // The launch bar's button can come a moment after the screen's.
    await waitFor(() => {
      expect(screen.getAllByRole('button', { name: 'Play' })).toHaveLength(2);
    });
    expect(
      screen.getByText(/Latest release · the installation is created when you first/),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: /sign in/i })).not.toBeInTheDocument();
  });

  it('opens Accounts at the first start: nobody plays as a made-up name', async () => {
    fakeBackend(snapshotFixture({ account: accountFixture() }));
    render(<App />);
    expect(await screen.findByRole('heading', { level: 2, name: 'Accounts' })).toBeVisible();
    expect(screen.getByText('No nick set')).toBeVisible();
    expect(screen.getByText('Set your nick in Accounts')).toBeVisible();
    expect(screen.queryByText('Player')).toBeNull();
  });

  it('sends a Play with nobody to play to Accounts instead of starting', async () => {
    const instance = instanceFixture({ health: 'ready' });
    const calls = fakeBackend(
      snapshotFixture({
        account: accountFixture(),
        instances: [instance],
        settings: { ...snapshotFixture().settings, selectedInstanceId: instance.id },
      }),
    );
    render(<App />);
    await screen.findByRole('heading', { level: 2, name: 'Accounts' });
    fireEvent.click(screen.getByRole('button', { name: 'Installations' }));
    const bar = await screen.findByRole('region', { name: 'Launch' });
    fireEvent.click(within(bar).getByRole('button', { name: 'Play' }));
    expect(await screen.findByRole('heading', { level: 2, name: 'Accounts' })).toBeVisible();
    expect(calls.map((c) => c.cmd)).not.toContain('launch_game');
    expect(calls.map((c) => c.cmd)).not.toContain('mods_check');
  });

  it('makes no installation for a quick Play with nobody to play', async () => {
    const calls = fakeBackend(
      snapshotFixture({
        account: accountFixture(),
        settings: { ...snapshotFixture().settings, startView: 'home' },
      }),
    );
    render(<App />);
    await screen.findByRole('heading', { level: 2, name: 'Accounts' });
    fireEvent.click(screen.getByRole('button', { name: 'Installations' }));
    const [play] = await screen.findAllByRole('button', { name: 'Play' });
    fireEvent.click(play as HTMLElement);
    expect(await screen.findByRole('heading', { level: 2, name: 'Accounts' })).toBeVisible();
    expect(calls.map((c) => c.cmd)).not.toContain('create_instance');
  });

  it('creates an installation through create_instance with a request id', async () => {
    const calls = fakeBackend(snapshotFixture());
    render(<App />);
    // The whole form opens from the screen made for no installation.
    fireEvent.click(await screen.findByRole('button', { name: 'All settings' }));
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: '  Creative  ' } });
    fireEvent.click(await screen.findByRole('button', { name: /^26\.3/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Create and download' }));

    const item = await screen.findByRole('button', { name: /Creative/ });
    expect(item).toHaveAttribute('aria-current', 'true');
    expect(within(item).getByText('Minecraft 26.3')).toBeVisible();
    const create = calls.find((c) => c.cmd === 'create_instance');
    expect(create?.args).toMatchObject({
      request: { payload: { displayName: '  Creative  ', versionId: '26.3' } },
    });
    expect((create?.args as { request: { requestId: string } }).request.requestId).toMatch(
      /^[0-9a-f-]{36}$/,
    );
  });

  it('shows backend validation errors for instance settings', async () => {
    const instance = instanceFixture();
    fakeBackend(
      snapshotFixture({
        instances: [instance],
        settings: { ...snapshotFixture().settings, selectedInstanceId: instance.id },
      }),
    );
    render(<App />);
    // An installation's settings open in place of its details, on the same screen.
    expect(await screen.findByText('4096 MiB')).toBeVisible();
    expect(screen.getByText('1280×720')).toBeVisible();
    expect(screen.queryByLabelText('Maximum memory (MiB)')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Installation settings' }));
    expect(
      screen.getByRole('heading', { level: 3, name: 'Installation settings' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Installations' })).toBeNull();
    const memory = await screen.findByRole('slider', { name: 'Memory' });
    expect(memory).toHaveValue('4096');
    expect(screen.getByText(/Between 1024 and 13108 MiB/)).toBeVisible();
    fireEvent.change(memory, { target: { value: '2048' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('maximum memory must be between');
  });

  it('explains an unavailable data directory', async () => {
    fakeBackend(
      snapshotFixture({
        dataRoot: {
          status: 'unavailable',
          path: null,
          error: {
            code: 'DATA_ROOT_LOCKED',
            message: 'Another running launcher is already using the data folder.',
            retryable: false,
            diagnosticId: 'd',
          },
        },
      }),
    );
    render(<App />);
    expect(await screen.findByRole('alert')).toHaveTextContent('Another open launcher');
  });

  it('offers a restart when the launcher folder is away, and no Play', async () => {
    const calls = fakeBackend(
      snapshotFixture({
        dataRoot: {
          status: 'unavailable',
          path: null,
          error: {
            code: 'STORAGE_UNAVAILABLE',
            message: 'Can’t access the launcher data.',
            retryable: false,
            diagnosticId: 'd',
          },
        },
      }),
    );
    render(<App />);
    expect(await screen.findByRole('alert')).toHaveTextContent('external drive');
    expect(screen.queryByRole('button', { name: /^Play/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Restart' }));
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'restart_launcher')).toBe(true);
    });
    // The review form needs that folder too: the site's page for writing to us opens.
    fireEvent.click(screen.getByRole('button', { name: 'Report this error' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'open_external')?.args).toEqual({ link: 'contact' });
    });
  });

  it('keeps Quit in the rail when the core cannot be reached', async () => {
    fakeBackend(snapshotFixture(), appInfoFixture, {
      get_app_snapshot: () => {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- mirrors the IPC error envelope
        throw { code: 'INTERNAL', message: 'Core failed.', retryable: true, diagnosticId: 'd' };
      },
    });
    render(<App />);
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Quit' })).toBeVisible();
  });

  it('navigates to settings and about', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('button', { name: 'Settings' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(screen.getByRole('radio', { name: 'Match system' })).toBeChecked();
    expect(await screen.findByText('/home/test/.local/share/launcher')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Make portable' })).toBeEnabled();

    chooseFromMore('About');
    expect(screen.getByRole('button', { name: 'More: About' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(screen.getByRole('button', { name: 'Settings' })).not.toHaveAttribute('aria-current');
    expect(await screen.findByText('linux / x86_64')).toBeVisible();
    expect(screen.queryByRole('region', { name: 'Microsoft sign-in setup' })).toBeNull();
    // The bundled fonts show their OFL notice.
    fireEvent.click(screen.getByText(/^Fonts: Public Sans, Golos Text and Noto Sans,/));
    expect(screen.getByText(/Copyright 2015 The Public Sans Project Authors/)).toBeVisible();
    expect(screen.getByText(/Copyright 2019 The Golos Text Project Authors/)).toBeVisible();
    expect(screen.getByText(/notofonts\/thai/)).toBeVisible();
  });

  it('opens diagnostics and the project source link from the UI only', async () => {
    const calls = fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    chooseFromMore('Diagnostics');
    expect(await screen.findByRole('region', { name: 'Export diagnostics' })).toBeVisible();
    chooseFromMore('About');
    fireEvent.click(await screen.findByRole('button', { name: 'Source code' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'open_external')?.args).toEqual({
        link: 'source_code',
      });
    });
    expect(screen.getByText(/Licence: GNU AGPL-3\.0\./)).toBeVisible();
  });

  it('shows the running operation in the header on every screen', async () => {
    fakeBackend(
      snapshotFixture({
        instances: [instanceFixture({ busy: true })],
        activeOperation: { kind: 'install', instanceId: instanceFixture().id, operationId: 'op-1' },
        operationProgress: {
          sessionEpoch: 'epoch-1',
          operationId: 'op-1',
          instanceId: instanceFixture().id,
          kind: 'install',
          sequence: 3,
          revision: 0,
          phase: 'downloading',
          downloadedBytes: 450,
          totalDownloadBytes: 1000,
          verifiedFiles: 1,
          totalFiles: 10,
          bytesPerSecond: null,
          currentFiles: [],
          approval: null,
          timestamp: '',
        },
      }),
    );
    render(<App />);
    // The Downloads row and the launch bar carry it; no separate chip in the rail.
    const header = await screen.findByRole('banner');
    expect(await within(header).findByRole('button', { name: 'Downloads' })).toHaveTextContent(
      'Downloads 45%',
    );
    const bar = screen.getByRole('region', { name: 'Launch' });
    expect(within(bar).getByRole('status')).toHaveTextContent('Installation: downloading');
    expect(within(bar).getByRole('progressbar', { name: 'Download progress' })).toHaveAttribute(
      'value',
      '45',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(within(header).getByRole('button', { name: 'Downloads' })).toHaveTextContent(
      'Downloads 45%',
    );
    expect(within(header).queryByText('Installing')).toBeNull();
  });

  it('asks before a large download on a metered connection, by itself', async () => {
    fakeBackend(
      snapshotFixture({
        instances: [instanceFixture({ busy: true })],
        activeOperation: { kind: 'install', instanceId: instanceFixture().id, operationId: 'op-m' },
        operationProgress: {
          sessionEpoch: 'epoch-1',
          operationId: 'op-m',
          instanceId: instanceFixture().id,
          kind: 'install',
          sequence: 1,
          revision: 0,
          phase: 'awaiting_approval',
          downloadedBytes: 0,
          totalDownloadBytes: null,
          verifiedFiles: 0,
          totalFiles: null,
          bytesPerSecond: null,
          currentFiles: [],
          approval: {
            bytes: 550 * 1024 * 1024,
            files: 3955,
            reason: 'large',
            monthBytes: 0,
            monthlyLimitMib: 0,
          },
          timestamp: '',
        },
      }),
    );
    render(<App />);
    const dialog = await screen.findByRole('dialog', { name: 'Download 550.0 MiB?' });
    expect(within(dialog).getByRole('button', { name: 'Download' })).toBeVisible();
    expect(dialog).toHaveFocus();
  });

  it('applies the theme chosen in settings', async () => {
    fakeBackend(snapshotFixture({ settings: { ...snapshotFixture().settings, theme: 'dark' } }));
    render(<App />);
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('dark');
    });
    // Kept for the next start's first paint and for the console window.
    expect(window.localStorage.getItem('launcher.theme')).toBe('dark');
    await act(async () => {
      await Promise.resolve();
    });
  });

  it('shows the main tabs in the rail and the other screens in the More menu', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    const nav = screen.getByRole('navigation', { name: 'Main' });
    const tabs = within(nav)
      .getAllByRole('button')
      .map((button) => button.textContent);
    expect(tabs).toEqual([
      'Servers',
      'Feed',
      'Installations',
      'Mods',
      'Worlds',
      'Skins',
      'Settings',
      'GTA RP',
    ]);
    // Not there yet: it looks off, and a press says so.
    const soon = within(nav).getByRole('button', { name: 'GTA RP' });
    expect(soon).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(soon);
    expect(screen.getByText('In development').parentElement).toHaveAttribute('role', 'status');
    const tools = screen.getByRole('navigation', { name: 'Friends, downloads and more' });
    expect(within(tools).getByRole('button', { name: /^More/ })).toBeVisible();
    expect(within(tools).getByRole('button', { name: 'Accounts' })).toBeVisible();
    // Quit is in the tray, the app menu and the window's close, not in the rail.
    expect(screen.queryByRole('button', { name: 'Quit' })).toBeNull();
    const more = moreButton();
    expect(more).toHaveAttribute('aria-haspopup', 'menu');
    expect(more).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('menu')).toBeNull();

    fireEvent.click(more);
    expect(more).toHaveAttribute('aria-expanded', 'true');
    const menu = screen.getByRole('menu', { name: 'More' });
    expect(more).toHaveAttribute('aria-controls', menu.id);
    expect(
      Array.from(menu.children, (item) =>
        item.getAttribute('role') === 'separator' ? '-' : item.textContent,
      ),
    ).toEqual([
      'Backups',
      'Screenshots',
      'Themes',
      '-',
      'Diagnostics',
      'Console',
      '-',
      'Leave a review',
      'About',
    ]);
    expect(within(menu).getByRole('menuitem', { name: 'Backups' })).toHaveFocus();
    // A second click closes it.
    fireEvent.click(more);
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('closes the Downloads panel when More opens', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    const tools = screen.getByRole('navigation', { name: 'Friends, downloads and more' });
    fireEvent.click(within(tools).getByRole('button', { name: 'Downloads' }));
    expect(screen.getByRole('region', { name: 'Downloads' })).toBeVisible();
    fireEvent.click(moreButton());
    expect(screen.getByRole('menu', { name: 'More' })).toBeVisible();
    expect(screen.queryByRole('region', { name: 'Downloads' })).toBeNull();
  });

  it('moves through the More menu with the keyboard', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    const more = moreButton();
    more.focus();
    fireEvent.keyDown(more, { key: 'ArrowDown' });
    const item = (name: string) => screen.getByRole('menuitem', { name });
    expect(item('Backups')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'ArrowDown' });
    expect(item('Screenshots')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'ArrowDown' });
    expect(item('Themes')).toHaveFocus();
    // The separator is skipped.
    fireEvent.keyDown(focused(), { key: 'ArrowDown' });
    expect(item('Diagnostics')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'End' });
    expect(item('About')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'ArrowDown' });
    expect(item('Backups')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'ArrowUp' });
    expect(item('About')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'Home' });
    expect(item('Backups')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'ArrowDown' });
    fireEvent.keyDown(focused(), { key: 'Enter' });

    expect(screen.queryByRole('menu')).toBeNull();
    const current = screen.getByRole('button', { name: 'More: Screenshots' });
    expect(current).toHaveFocus();
    expect(current).toHaveAttribute('aria-current', 'page');
    expect(current).toHaveAttribute('aria-expanded', 'false');
    expect(screen.getByRole('button', { name: 'Installations' })).not.toHaveAttribute(
      'aria-current',
    );

    // ArrowUp opens on the last item, Space chooses.
    fireEvent.keyDown(current, { key: 'ArrowUp' });
    expect(item('About')).toHaveFocus();
    expect(item('Screenshots')).toHaveAttribute('aria-current', 'page');
    fireEvent.keyDown(focused(), { key: ' ' });
    expect(screen.getByRole('button', { name: 'More: About' })).toHaveFocus();
    expect(await screen.findByText('linux / x86_64')).toBeVisible();

    // Enter and Space on the button open the menu too.
    fireEvent.keyDown(moreButton(), { key: 'Enter' });
    expect(item('Backups')).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'Escape' });
    fireEvent.keyDown(moreButton(), { key: ' ' });
    expect(item('Backups')).toHaveFocus();

    // A row tab takes the current mark back from More.
    fireEvent.keyDown(focused(), { key: 'Escape' });
    fireEvent.click(screen.getByRole('button', { name: 'Accounts' }));
    expect(moreButton()).toHaveAccessibleName('More');
    expect(moreButton()).not.toHaveAttribute('aria-current');
  });

  it('closes the More menu with Escape, Tab or a click elsewhere', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    const more = moreButton();

    fireEvent.keyDown(more, { key: 'ArrowDown' });
    fireEvent.keyDown(screen.getByRole('menuitem', { name: 'Backups' }), { key: 'ArrowDown' });
    fireEvent.keyDown(focused(), { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(more).toHaveFocus();
    expect(more).toHaveAttribute('aria-expanded', 'false');
    // Nothing was chosen.
    expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
      'aria-current',
      'page',
    );

    fireEvent.click(more);
    expect(screen.getByRole('menu')).toBeVisible();
    fireEvent.pointerDown(screen.getByRole('main'));
    expect(screen.queryByRole('menu')).toBeNull();
    expect(more).toHaveFocus();

    fireEvent.click(more);
    fireEvent.keyDown(focused(), { key: 'Tab' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(more).toHaveFocus();

    // A press inside the menu does not close it.
    fireEvent.click(more);
    fireEvent.pointerDown(screen.getByRole('menuitem', { name: 'Diagnostics' }));
    expect(screen.getByRole('menu')).toBeVisible();
  });

  it('opens the console window from the More menu', async () => {
    let fail = false;
    const calls = fakeBackend(snapshotFixture(), appInfoFixture, {
      open_console: () => {
        if (fail) {
          // The Rust core rejects with a plain error envelope.
          // eslint-disable-next-line @typescript-eslint/only-throw-error
          throw {
            code: 'INTERNAL',
            message: 'The console window could not be opened.',
            retryable: false,
            diagnosticId: 'diag-2',
          };
        }
        return null;
      },
    });
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    chooseFromMore('Console');
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'open_console')).toHaveLength(1);
    });
    // The console is a window, not a screen: the current screen stays.
    expect(moreButton()).toHaveAccessibleName('More');
    expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
      'aria-current',
      'page',
    );

    fail = true;
    fireEvent.keyDown(moreButton(), { key: 'ArrowUp' });
    fireEvent.keyDown(focused(), { key: 'ArrowUp' });
    fireEvent.keyDown(focused(), { key: 'ArrowUp' });
    expect(screen.getByRole('menuitem', { name: 'Console' })).toHaveFocus();
    fireEvent.keyDown(focused(), { key: 'Enter' });
    expect(await screen.findByText('The console window could not be opened.')).toBeVisible();
    expect(calls.filter((c) => c.cmd === 'open_console')).toHaveLength(2);
  });

  it('opens the console as a screen on a phone, which Back closes', async () => {
    const agent = vi.spyOn(window.navigator, 'userAgent', 'get');
    agent.mockReturnValue('Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36');
    // A step back comes back as a popstate, as in a browser.
    const steps = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    try {
      const calls = fakeBackend(snapshotFixture(), appInfoFixture, {
        read_console: () => ({ entries: [], lastSeq: 0, missed: 0 }),
      });
      render(<App />);
      const title = await screen.findByRole('heading', { name: 'What do you want to play?' });
      chooseFromMore('Console');
      // No window on a phone: a screen in place of the page, kept under it.
      expect(await screen.findByRole('heading', { name: 'Console' })).toBeVisible();
      expect(title).not.toBeVisible();
      expect(calls.filter((c) => c.cmd === 'open_console')).toHaveLength(0);
      fireEvent.click(screen.getByRole('button', { name: 'Back' }));
      expect(screen.queryByRole('heading', { name: 'Console' })).toBeNull();
      expect(title).toBeVisible();
    } finally {
      steps.mockRestore();
      agent.mockRestore();
    }
  });

  it('opens the start screen chosen in settings', async () => {
    fakeBackend(snapshotFixture({ settings: settingsWith({ startView: 'account' }) }));
    render(<App />);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Accounts' })).toHaveAttribute(
        'aria-current',
        'page',
      );
    });
    expect(screen.queryByRole('heading', { name: 'What do you want to play?' })).toBeNull();
  });

  it('opens the last screen when asked to, and remembers the next one', async () => {
    const calls = fakeBackend(
      snapshotFixture({ settings: settingsWith({ startView: 'last', lastView: 'account' }) }),
    );
    render(<App />);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Accounts' })).toHaveAttribute(
        'aria-current',
        'page',
      );
    });
    fireEvent.click(screen.getByRole('button', { name: 'Installations' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { lastView: 'home' } },
      });
    });
    // Settings and the More menu's screens are never remembered.
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    chooseFromMore('Backups');
    chooseFromMore('Diagnostics');
    await act(async () => {
      await Promise.resolve();
    });
    expect(calls.filter((c) => c.cmd === 'set_app_settings')).toHaveLength(1);
  });

  it('remembers nothing unless the last screen is the start screen', async () => {
    const calls = fakeBackend(snapshotFixture({ settings: settingsWith({ startView: 'home' }) }));
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    fireEvent.click(screen.getByRole('button', { name: 'Accounts' }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(calls.some((c) => c.cmd === 'set_app_settings')).toBe(false);
  });

  it('opens the feed at start, and hides it while it is switched off', async () => {
    const calls = fakeBackend(snapshotFixture({ settings: settingsWith({ startView: 'feed' }) }));
    const { unmount } = render(<App />);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Feed' })).toHaveAttribute('aria-current', 'page');
    });
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'feed_get')).toBe(true);
    });
    unmount();

    const off = settingsWith({
      startView: 'feed',
      feed: { ...snapshotFixture().settings.feed, enabled: false },
    });
    const quiet = fakeBackend(snapshotFixture({ settings: off }));
    render(<App />);
    expect(await screen.findByRole('heading', { name: 'What do you want to play?' })).toBeVisible();
    const nav = screen.getByRole('navigation', { name: 'Main' });
    expect(within(nav).queryByRole('button', { name: 'Feed' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    // Off means the launcher asks the feed for nothing.
    expect(quiet.some((c) => c.cmd.startsWith('feed_'))).toBe(false);
  });

  it('comes back after a crash on its installation, with the crash card, once', async () => {
    localStorage.clear();
    const instance = instanceFixture({ id: 'i-crash', displayName: 'Crashed one' });
    const crashed = snapshotFixture({
      instances: [instance],
      settings: settingsWith({ startView: 'feed', selectedInstanceId: instance.id }),
      lastRun: {
        runId: 'run-crash',
        kind: 'game',
        instanceId: instance.id,
        state: 'failed',
        startedAt: '2026-12-05T06:00:00Z',
        endedAt: '2026-12-05T06:10:00Z',
        exitCode: 1,
        signal: null,
        durationMs: 600_000,
        error: null,
        diagnosis: {
          kind: 'out_of_memory',
          details: {},
          evidence: [],
          suspects: [],
          report: null,
          actions: ['memory_settings'],
          notes: [],
        },
        outputTail: [],
        outputLinesDropped: 0,
        loggingDegraded: false,
        drainTimedOut: false,
        server: null,
      },
    });
    fakeBackend(crashed);
    const { unmount } = render(<App />);
    // A window says what happened and fixes it right there.
    const window = await screen.findByRole('dialog', { name: 'The game ran out of memory' });
    expect(within(window).getByText(/^Crashed one · Minecraft /)).toBeVisible();
    expect(within(window).getByRole('button', { name: 'Memory settings' })).toBeVisible();
    fireEvent.click(within(window).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    // Opened again from another screen, its settings are the installation's.
    fireEvent.click(screen.getByRole('button', { name: 'Feed' }));
    act(() => {
      openCrashSheet();
    });
    fireEvent.click(await screen.findByRole('button', { name: 'Memory settings' }));
    expect(await screen.findByRole('slider', { name: 'Memory' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Installations' }));
    // Behind it, the installation with its crash card.
    expect(screen.getByRole('heading', { name: 'Why the game stopped' })).toBeVisible();
    expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    unmount();
    // The next window opens on the start screen as usual.
    fakeBackend(crashed);
    render(<App />);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Feed' })).toHaveAttribute('aria-current', 'page');
    });
  });

  it('says under the feed that statistics are sent, and opens Privacy from there', async () => {
    const unseen = { stats: true, statsNoticeSeen: false };
    const calls = fakeBackend(
      snapshotFixture({ settings: settingsWith({ ...unseen, startView: 'feed' }) }),
    );
    const { unmount } = render(<App />);
    const line = await screen.findByText(/sends anonymous statistics with no ID/);
    // At the bottom of the feed.
    expect(screen.getByRole('main').lastElementChild?.contains(line)).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Privacy settings' }));
    expect(await screen.findByRole('tab', { name: 'Privacy' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.getByRole('switch', { name: /Anonymous statistics/ })).toBeChecked();
    expect(screen.queryByText(/sends anonymous statistics with no ID/)).toBeNull();
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.cmd === 'set_app_settings' &&
            JSON.stringify(c.args).includes('"statsNoticeSeen":true'),
        ),
      ).toBe(true);
    });
    unmount();

    // With the feed off, under the installations.
    const off = settingsWith({
      ...unseen,
      feed: { ...snapshotFixture().settings.feed, enabled: false },
    });
    fakeBackend(snapshotFixture({ settings: off }));
    render(<App />);
    const under = await screen.findByText(/sends anonymous statistics with no ID/);
    expect(screen.getByRole('main').lastElementChild?.contains(under)).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(screen.queryByText(/sends anonymous statistics with no ID/)).toBeNull();
  });

  it("installs the feed's newest version through the new-installation form", async () => {
    const feed = {
      format: 1,
      generated: '2026-10-19T12:00:00Z',
      lang: 'en',
      versions: [
        {
          id: 'j-1-21-1',
          title: 'Minecraft 1.21.1',
          date: '2026-10-14T15:00:00Z',
          summary: '',
          translated: false,
          version: '1.21.1',
          kind: 'release',
          image: null,
          imageWidth: null,
          imageHeight: null,
          url: null,
        },
      ],
      news: [],
      videos: [],
      streams: [],
      cycle: null,
      latest: { release: null, snapshot: null },
      events: [],
      announcements: [],
      tip: null,
      fetched: {},
    };
    fakeBackend(
      snapshotFixture({ settings: settingsWith({ startView: 'feed' }) }),
      appInfoFixture,
      {
        feed_get: () => ({ feed, stale: false, problem: null, early: false }),
        feed_own_videos: () => [],
        feed_own_streams: () => [],
      },
    );
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Install 1.21.1' }));
    expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    // The latest release would be 26.3; the feed's version is chosen instead.
    await waitFor(() => {
      expect(screen.getByLabelText('Name')).toHaveValue('1.21.1');
    });
    // Settings has the feed's own section.
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Feed' }));
    expect(screen.getByRole('switch', { name: /Show the feed/ })).toBeChecked();
  });

  it('opens the skins screen when it is the start screen', async () => {
    for (const settings of [
      settingsWith({ startView: 'skins' }),
      settingsWith({ startView: 'last', lastView: 'skins' }),
    ]) {
      fakeBackend(snapshotFixture({ settings }));
      const { unmount } = render(<App />);
      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Skins' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });
      // Without a launcher account the wardrobe shows our skins, the first one tried on,
      // and signing in is right there.
      expect(await screen.findByRole('region', { name: 'Trying on' })).toBeVisible();
      expect(screen.getByRole('button', { name: 'Sign in' })).toBeVisible();
      unmount();
    }
  });

  it('opens Installations while something runs, whatever the start screen', async () => {
    fakeBackend(
      snapshotFixture({
        settings: settingsWith({ startView: 'account' }),
        instances: [instanceFixture({ busy: true })],
        activeOperation: { kind: 'install', instanceId: instanceFixture().id, operationId: 'op-1' },
      }),
    );
    render(<App />);
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
        'aria-current',
        'page',
      );
    });
  });

  it('saves the start screen chosen in settings', async () => {
    const calls = fakeBackend(snapshotFixture());
    render(<App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Settings' }));
    const picker = screen.getByRole('combobox', { name: 'Open on startup' });
    expect(picker).toHaveValue('home');
    expect(
      within(picker)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['Feed', 'Installations', 'Mods', 'Skins', 'Accounts', 'Last opened']);
    fireEvent.change(picker, { target: { value: 'last' } });
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { startView: 'last' } },
      });
    });
  });

  it('names the More menu right to left', async () => {
    fakeBackend(snapshotFixture({ settings: settingsWith({ language: 'ar' }) }));
    render(<App />);
    const more = await screen.findByRole('button', { name: 'المزيد' }, { timeout: 5000 });
    expect(document.documentElement.dir).toBe('rtl');
    fireEvent.click(more);
    fireEvent.click(screen.getByRole('menuitem', { name: 'لقطات الشاشة' }));
    expect(screen.getByRole('button', { name: 'المزيد: لقطات الشاشة' })).toHaveAttribute(
      'aria-current',
      'page',
    );
  });

  it('puts Find in the rail, after the brand and outside the main tabs', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    const find = screen.getByRole('button', { name: 'Find' });
    const nav = screen.getByRole('navigation', { name: 'Main' });
    expect(nav).not.toContainElement(find);
    // The rail: the header that holds the main tabs (a screen's own header is no banner
    // in a browser, but the test library counts every header as one).
    expect(find.closest('header')).toContainElement(nav);
    expect(find.compareDocumentPosition(nav) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(find).toHaveAttribute('aria-expanded', 'false');
    // Only the word: no key caps.
    expect(find).toHaveTextContent(/^Find$/);
    expect(find).toHaveAccessibleName('Find');
    // The closed palette leaves nothing behind that screens' names could collide with.
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'Search the launcher' })).toBeNull();
    // Focus can land on the screen itself when what the palette was opened from is gone.
    expect(screen.getByRole('main')).toHaveAttribute('tabindex', '-1');
  });
  it('closes the More menu when focus moves on, not when the window loses it', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    fireEvent.click(moreButton());
    const menu = screen.getByRole('menu');
    const first = within(menu).getAllByRole('menuitem')[0];
    if (first === undefined) throw new Error('The More menu is empty.');
    // The window losing focus: no element gets it.
    fireEvent.blur(first, { relatedTarget: null });
    expect(screen.getByRole('menu')).toBeVisible();
    // Ctrl+K: the palette's field takes focus and the menu closes behind it.
    fireEvent.keyDown(window, { key: 'k', code: 'KeyK', ctrlKey: true });
    const field = await screen.findByRole('combobox', { name: 'Search the launcher' });
    expect(field).toHaveFocus();
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('keeps the More menu working with the mouse where presses move focus', async () => {
    fakeBackend(snapshotFixture());
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });
    fireEvent.click(moreButton());
    const about = within(screen.getByRole('menu')).getByRole('menuitem', { name: 'About' });
    // A press in the menu, on an item or its padding, leaves focus where it is.
    expect(fireEvent.mouseDown(screen.getByRole('menu'))).toBe(false);
    expect(fireEvent.mouseDown(about)).toBe(false);

    // WebKit on macOS: a press on the button takes focus off the item to the screen;
    // the click then closes the menu instead of finding it closed and opening it.
    fireEvent.pointerDown(moreButton(), { button: 0 });
    fireEvent.blur(focused(), { relatedTarget: screen.getByRole('main') });
    expect(screen.getByRole('menu')).toBeVisible();
    fireEvent.pointerUp(moreButton(), { button: 0 });
    fireEvent.click(moreButton());
    expect(screen.queryByRole('menu')).toBeNull();

    // The same press dragged off the button clicks nothing: the menu, with focus
    // outside it, closes.
    fireEvent.click(moreButton());
    expect(screen.getByRole('menu')).toBeVisible();
    fireEvent.pointerDown(moreButton(), { button: 0 });
    fireEvent.blur(focused(), { relatedTarget: screen.getByRole('main') });
    screen.getByRole('main').focus();
    fireEvent.pointerUp(document.body, { button: 0 });
    await waitFor(() => {
      expect(screen.queryByRole('menu')).toBeNull();
    });

    // Items still choose.
    chooseFromMore('About');
    expect(screen.getByRole('button', { name: 'More: About' })).toHaveAttribute(
      'aria-current',
      'page',
    );
  });

  it('keeps Worlds in the menu of a phone too low on its side for its tab', async () => {
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === SIDEWAYS,
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    try {
      fakeBackend(snapshotFixture());
      render(<App />);
      const tabs = await screen.findByRole('navigation', { name: 'Sections' });
      expect(within(tabs).queryByRole('button', { name: 'Worlds' })).toBeNull();
      const tabbed = (name: string) =>
        screen
          .getAllByRole('button', { name })
          .find((b) => b.getAttribute('title') === name)
          ?.hasAttribute('data-tabbed');
      expect(tabbed('Mods')).toBe(true);
      expect(tabbed('Worlds')).toBe(false);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('stands the screens and Play in one column on a phone’s side', async () => {
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === SIDEWAYS || query === '(min-height: 370px)',
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    try {
      const chosen = instanceFixture();
      const snapshot = snapshotFixture({ instances: [chosen] });
      snapshot.settings = { ...snapshot.settings, selectedInstanceId: chosen.id };
      fakeBackend(snapshot);
      render(<App />);
      const tabs = await screen.findByRole('navigation', { name: 'Sections' });
      expect(
        within(tabs)
          .getAllByRole('button')
          .map((b) => b.textContent),
      ).toEqual(['Servers', 'Feed', 'Installations', 'Mods', 'Worlds', 'Menu']);
      // The installation is chosen in the bar itself.
      const bar = screen.getByRole('region', { name: 'Launch' });
      expect(within(bar).getByRole('combobox', { name: /Installations/ })).toBeVisible();
      // Every screen stands in the menu at once, without "More".
      fireEvent.click(within(tabs).getByRole('button', { name: 'Menu' }));
      const themes = await screen.findByRole('button', { name: 'Themes' });
      const rail = themes.closest('[data-open]');
      expect(rail).not.toBeNull();
      fireEvent.click(themes);
      await waitFor(() => {
        expect(rail).not.toHaveAttribute('data-open');
      });
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('puts the screens in tabs and a drawer on a phone', async () => {
    // A phone's width: `(max-width: 600px)` matches.
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === '(max-width: 600px)',
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    try {
      fakeBackend(snapshotFixture());
      render(<App />);
      const tabs = await screen.findByRole('navigation', { name: 'Sections' });
      expect(
        within(tabs)
          .getAllByRole('button')
          .map((b) => b.textContent),
      ).toEqual(['Servers', 'Feed', 'Installations', 'Mods', 'Menu']);
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Installations' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });

      // Menu opens the rail as a drawer, its current screen taking the focus; the page
      // under it cannot be reached.
      const menu = within(tabs).getByRole('button', { name: 'Menu' });
      fireEvent.click(menu);
      expect(menu).toHaveAttribute('aria-expanded', 'true');
      const rail = document.getElementById(menu.getAttribute('aria-controls') ?? '');
      if (rail === null) throw new Error('Menu controls no drawer');
      expect(rail).toHaveAttribute('data-open');
      expect(menu.closest('[inert]')).not.toBeNull();
      expect(document.activeElement).toBe(
        within(rail).getByRole('button', { name: 'Installations' }),
      );

      // Escape closes it and gives the focus back to Menu.
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(rail).not.toHaveAttribute('data-open');
      expect(document.activeElement).toBe(menu);

      // A screen chosen in the drawer closes it, and Menu shows which screen is open.
      fireEvent.click(menu);
      fireEvent.click(within(rail).getByRole('button', { name: 'Skins' }));
      expect(rail).not.toHaveAttribute('data-open');
      expect(within(tabs).getByRole('button', { name: 'Skins' })).toHaveAttribute(
        'aria-expanded',
        'false',
      );

      // So does its close button.
      fireEvent.click(within(tabs).getByRole('button', { name: 'Skins' }));
      fireEvent.click(within(rail).getByRole('button', { name: 'Close menu' }));
      expect(rail).not.toHaveAttribute('data-open');
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('steps back through drawer and visited views on Android Back without looping', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    const push = vi.spyOn(window.history, 'pushState').mockImplementation(() => undefined);
    const back = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === '(max-width: 600px)',
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    try {
      fakeBackend(snapshotFixture());
      const { unmount } = render(<App />);
      const tabs = await screen.findByRole('navigation', { name: 'Sections' });
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Installations' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });

      // Opening the drawer and pressing Back closes only the drawer.
      const menu = within(tabs).getByRole('button', { name: 'Menu' });
      fireEvent.click(menu);
      const rail = document.getElementById(menu.getAttribute('aria-controls') ?? '');
      if (rail === null) throw new Error('Menu controls no drawer');
      expect(rail).toHaveAttribute('data-open');
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      expect(rail).not.toHaveAttribute('data-open');
      expect(document.activeElement).toBe(menu);

      // Navigate home -> mods -> settings -> mods (deduplicates to [home, settings]).
      fireEvent.click(within(tabs).getByRole('button', { name: 'Mods' }));
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Mods' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });
      fireEvent.click(menu);
      fireEvent.click(within(rail).getByRole('button', { name: 'Settings' }));
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Settings' })).toBeInTheDocument();
      });
      fireEvent.click(within(tabs).getByRole('button', { name: 'Mods' }));
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Mods' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });

      // First Back returns to Settings; second returns to Installations (root) and empties history.
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Settings' })).toBeInTheDocument();
      });
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Installations' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });

      // Returning directly to the root screen clears history so Back hands off to Android.
      fireEvent.click(within(tabs).getByRole('button', { name: 'Mods' }));
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Mods' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });
      const backsBeforeRoot = back.mock.calls.length;
      fireEvent.click(within(tabs).getByRole('button', { name: 'Installations' }));
      await waitFor(() => {
        expect(within(tabs).getByRole('button', { name: 'Installations' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });
      expect(back.mock.calls.length).toBeGreaterThan(backsBeforeRoot);
      unmount();
    } finally {
      vi.unstubAllGlobals();
      push.mockRestore();
      back.mockRestore();
      agent.mockRestore();
    }
  });

  it('asks before leaving unsaved settings on Android Back and closes the dialog on a second Back', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    const push = vi.spyOn(window.history, 'pushState').mockImplementation(() => undefined);
    const back = vi.spyOn(window.history, 'back').mockImplementation(() => {
      window.dispatchEvent(new PopStateEvent('popstate'));
    });
    try {
      fakeBackend(snapshotFixture());
      const { unmount } = render(<App />);
      fireEvent.click(await screen.findByRole('button', { name: 'Settings' }));
      fireEvent.click(await screen.findByRole('tab', { name: 'Installation defaults' }));
      fireEvent.click(await screen.findByRole('switch', { name: /Match to this phone/ }));

      // First Back opens the unsaved-changes dialog instead of leaving Settings.
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      const dialog = await screen.findByRole('dialog');
      expect(dialog).toBeVisible();

      // Second Back dismisses the dialog and stays on Settings.
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      await waitFor(() => {
        expect(screen.queryByRole('dialog')).toBeNull();
      });
      expect(screen.getByRole('button', { name: 'Settings' })).toHaveAttribute(
        'aria-current',
        'page',
      );

      // Third Back asks again; discarding returns to Installations.
      act(() => {
        window.dispatchEvent(new PopStateEvent('popstate'));
      });
      const again = await screen.findByRole('dialog');
      fireEvent.click(within(again).getByRole('button', { name: 'Don’t save' }));
      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Installations' })).toHaveAttribute(
          'aria-current',
          'page',
        );
      });
      unmount();
    } finally {
      push.mockRestore();
      back.mockRestore();
      agent.mockRestore();
    }
  });

  it('shows a dismissible banner and menu badge when reviews://unseen arrives, and opens My reviews', async () => {
    fakeBackend(
      snapshotFixture({ settings: settingsWith({ startView: 'home' }) }),
      appInfoFixture,
      {
        reviews_mine: () => ({
          reviews: [
            {
              id: 7,
              sentAt: '2026-10-17T00:00:00Z',
              kind: 'bug',
              category: 'launch',
              subcategory: 'crashes',
              subject: 'Crash on start',
              excerpt: 'Details',
              account: false,
              status: 'answered',
              reply: 'Fixed in the next release',
              replied: '2026-10-17T01:00:00Z',
              replySeen: false,
            },
          ],
          unseen: 1,
          waiting: 0,
        }),
        reviews_seen: () => null,
      },
    );
    render(<App />);
    await screen.findByRole('heading', { name: 'What do you want to play?' });

    const main = screen.getByRole('main');

    // Banner appears with the unread reply message.
    const banner = await within(main).findByRole('status');
    expect(within(banner).getByText('1 new reply to your review')).toBeVisible();

    // MoreMenu shows the unread count badge directly on the Reviews entry.
    fireEvent.click(screen.getByRole('button', { name: /More/ }));
    const reviewItem = await screen.findByRole('menuitem', { name: /Leave a review/ });
    expect(within(reviewItem).getByText('1')).toBeVisible();

    // Dismissing hides the banner for count 1, and a live reviews://unseen(2) shows it again.
    fireEvent.click(within(banner).getByRole('button', { name: 'Close' }));
    expect(within(main).queryByText('1 new reply to your review')).toBeNull();
    await act(async () => {
      await emit('reviews://unseen', 2);
    });
    const updatedBanner = await within(main).findByRole('status');
    expect(within(updatedBanner).getByText('2 new replies to your reviews')).toBeVisible();

    // Clicking "My reviews" in the banner opens Reviews directly on the My reviews tab.
    fireEvent.click(within(updatedBanner).getByRole('button', { name: 'My reviews' }));
    expect(await screen.findByText('Fixed in the next release')).toBeVisible();
    expect(screen.getByRole('tab', { name: /My reviews/ })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('shows the gamepad’s buttons at the foot of the window, for where the focus is', async () => {
    const instance = instanceFixture();
    fakeBackend(snapshotFixture({ instances: [instance] }));
    render(<App />);
    await screen.findAllByText(instance.displayName);
    try {
      act(() => {
        setPadMode({ on: true, layout: 'xbox' });
      });
      const note = await screen.findByRole('note', { name: 'Gamepad buttons' });
      expect(note).toHaveTextContent('Sections');
      expect(note).toHaveTextContent('Big screen');
      act(() => {
        openBigScreen();
      });
      await waitFor(() => {
        expect(document.querySelector('[data-big-screen]')).not.toBeNull();
      });
      act(() => {
        setPadMode({ on: true, layout: 'playstation' });
      });
      fireEvent.focusIn(document.body);
      await waitFor(() => {
        expect(screen.getByRole('note', { name: 'Gamepad buttons' })).toHaveTextContent(
          'Normal view',
        );
      });
    } finally {
      act(() => {
        setPadMode({ on: false, layout: 'xbox' });
      });
    }
  });
});
