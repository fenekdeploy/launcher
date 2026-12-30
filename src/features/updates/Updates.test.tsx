import { fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { UpdateView } from '../../lib/contracts';
import { loadLanguage, setLanguage } from '../../lib/strings';
import { useUnsaved } from '../../lib/unsaved';
import { LeaveDialog } from '../../app/LeaveDialog';
import { snapshotFixture } from '../../test/fixtures';
import { resetSpace, useSpace } from '../space/spaceStore';
import { notesFor } from './notes';
import { UpdateBadge } from './UpdateBadge';
import { UpdateReadyBar } from './UpdateReadyBar';
import { UpdateSettings } from './UpdateSettings';
import { WhatsNew } from './WhatsNew';

const view = (overrides: Partial<UpdateView>): UpdateView => ({
  ...snapshotFixture().update,
  version: '0.2.0',
  notes: { en: 'Faster downloads', ru: 'Быстрее загрузки' },
  ...overrides,
});

function calls() {
  const seen: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    seen.push({ cmd, args });
    if (cmd === 'check_for_update' || cmd === 'download_update') return view({ phase: 'idle' });
    if (cmd === 'get_app_snapshot') return snapshotFixture();
    return null;
  });
  return seen;
}

describe('launcher updates', () => {
  afterEach(() => {
    setLanguage('en');
    resetSpace();
  });

  it('a window the tray made anew opens the update dialog the tray asked for', async () => {
    mockIPC((cmd) => (cmd === 'tray_asked' ? { hosting: false } : null));
    render(<UpdateBadge update={view({ phase: 'ready', downloaded: 10, total: 10 })} />);
    expect(await screen.findByRole('dialog', { name: 'Launcher 0.2.0' })).toBeInTheDocument();
  });

  it('stays out of the way until there is an update', () => {
    const { container } = render(<UpdateBadge update={view({ phase: 'idle' })} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('offers a restart when the update is ready, or waits for the close', async () => {
    const seen = calls();
    render(<UpdateBadge update={view({ phase: 'ready', downloaded: 10, total: 10 })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is ready' }));
    const dialog = screen.getByRole('dialog', { name: 'Launcher 0.2.0' });
    expect(dialog).toHaveTextContent('What’s new: Faster downloads');
    expect(dialog).toHaveTextContent('It’ll install when you close the launcher');
    // The safe choice takes the focus: Enter never restarts by accident.
    expect(screen.getByRole('button', { name: 'When I close the launcher' })).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'Restart now' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'restart_to_update')).toBe(true);
    });
  });

  it('offers Install in a sheet on a phone as soon as the update is ready', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    vi.resetModules();
    const { UpdateBadge: PhoneBadge } = await import('./UpdateBadge');
    const seen = calls();
    render(
      <PhoneBadge update={view({ phase: 'ready', downloaded: 48_000_000, total: 48_000_000 })} />,
    );
    // Nobody has to find it in the menu: the sheet opens by itself.
    const sheet = screen.getByRole('dialog', { name: 'Version 0.2.0 is out' });
    expect(sheet).toHaveTextContent('Fenek Launcher 0.2.0');
    expect(sheet).toHaveTextContent('downloaded');
    expect(sheet).toHaveTextContent('Faster downloads');
    expect(screen.queryByRole('button', { name: 'Restart now' })).toBeNull();
    fireEvent.click(within(sheet).getByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'restart_to_update')).toBe(true);
    });
    agent.mockRestore();
  });

  it('leads a phone’s menu with the update and its Install, without a dot', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    vi.resetModules();
    const { UpdateBadge: PhoneBadge } = await import('./UpdateBadge');
    const seen = calls();
    const { container } = render(<PhoneBadge update={view({ phase: 'ready' })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Later' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(container.querySelector('[class*="Dot"]')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'restart_to_update')).toBe(true);
    });
    agent.mockRestore();
  });

  it('offers a phone the update again once the game is over', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    vi.resetModules();
    const { UpdateBadge: PhoneBadge } = await import('./UpdateBadge');
    calls();
    const ready = view({ phase: 'ready', downloaded: 48_000_000, total: 48_000_000 });
    const { rerender } = render(<PhoneBadge update={ready} />);
    fireEvent.click(screen.getByRole('button', { name: 'Later' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    // Closed once, it stays closed while nothing changes, and while the game plays.
    rerender(<PhoneBadge update={{ ...ready }} />);
    rerender(<PhoneBadge update={ready} inGame />);
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(<PhoneBadge update={ready} />);
    expect(screen.getByRole('dialog', { name: 'Version 0.2.0 is out' })).toBeVisible();
    agent.mockRestore();
  });

  it('keeps a phone’s update sheet closed while the game plays', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    vi.resetModules();
    const { UpdateBadge: PhoneBadge } = await import('./UpdateBadge');
    calls();
    const ready = view({ phase: 'ready', downloaded: 48_000_000, total: 48_000_000 });
    // The download ended during the game: the sheet waits for the game to end.
    const { rerender } = render(<PhoneBadge update={ready} inGame />);
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(<PhoneBadge update={ready} />);
    expect(screen.getByRole('dialog', { name: 'Version 0.2.0 is out' })).toBeVisible();
    agent.mockRestore();
  });

  it('shows a phone how to allow installs, then opens Android’s page for it', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    vi.resetModules();
    const { UpdateBadge: PhoneBadge } = await import('./UpdateBadge');
    const seen = calls();
    render(<PhoneBadge update={view({ phase: 'ready', needsPermission: true })} />);
    const sheet = screen.getByRole('dialog', { name: 'Allow installing' });
    expect(sheet).toHaveTextContent('Allow from this source');
    fireEvent.click(screen.getByRole('button', { name: 'Open settings' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'restart_to_update')).toBe(true);
    });
    agent.mockRestore();
  });

  it('downloads on a press on a phone, with the progress in the button', async () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (Linux; Android 14)');
    vi.resetModules();
    const { UpdateBadge: PhoneBadge } = await import('./UpdateBadge');
    const seen = calls();
    const { rerender } = render(<PhoneBadge update={view({ phase: 'available' })} />);
    // An offer waits a moment: on Wi-Fi the download starts by itself instead.
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Update' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'download_update')).toBe(true);
    });
    rerender(
      <PhoneBadge
        update={view({ phase: 'downloading', downloaded: 21_000_000, total: 48_000_000 })}
      />,
    );
    expect(screen.getByRole('status')).toHaveTextContent(/Downloading… .* of /);
    expect(screen.getByRole('button', { name: 'Hide' })).toBeVisible();
    agent.mockRestore();
  });

  it('downloads on a press, links .deb installs, and says why a step failed', async () => {
    const seen = calls();
    const { unmount } = render(
      <UpdateBadge update={view({ phase: 'available', mandatory: true })} />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    expect(screen.getByRole('dialog', { name: 'Required update 0.2.0' })).toBeVisible();
    expect(screen.queryByText('This update is required.')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Download' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'download_update')).toBe(true);
    });
    unmount();

    render(
      <UpdateBadge
        update={view({ phase: 'notice', downloadUrl: 'https://upd.lapi.sh/releases/0.2.0/x.deb' })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    expect(screen.getByText(/Your system’s package manager updates/)).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Download the new version' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'open_update_page')).toBe(true);
    });
  });

  it('says that the update needs space, and opens the window that makes it', async () => {
    const space = { need: 172 * 1024 ** 2, free: 60 * 1024 ** 2, dataDisk: true, disk: 'C:' };
    const seen = calls();
    render(
      <>
        <UpdateReadyBar update={view({ phase: 'failed', error: 'storage', space })} />
        <UpdateBadge update={view({ phase: 'failed', error: 'storage', space })} />
      </>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      'Not enough space for the updateYou need 172.0 MiB, but only 60.0 MiB is free.',
    );
    fireEvent.click(screen.getByRole('button', { name: 'The update needs space' }));
    const dialog = screen.getByRole('dialog');
    // Nothing to download by hand and nothing to retry: only room is missing.
    expect(within(dialog).queryByRole('button', { name: 'Try again' })).toBeNull();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Free up space' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(renderHook(() => useSpace()).result.current.open).toEqual(
      expect.objectContaining({ update: space, need: space.need }),
    );
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'download_update')).toBe(false);
    });
  });

  it('explains a refused signature in the interface language', async () => {
    calls();
    setLanguage(await loadLanguage('ru'));
    render(<UpdateBadge update={view({ phase: 'failed', error: 'signature' })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Не удалось обновить' }));
    expect(
      screen.getByText('Подпись обновления не прошла проверку, поэтому оно не установлено.'),
    ).toBeVisible();
    expect(screen.getByText('Быстрее загрузки')).toBeVisible();
    expect(notesFor({ en: 'A', ru: 'Б' })).toBe('Б');
    expect(notesFor({ en: 'A' })).toBe('A');
    expect(notesFor({})).toBeNull();
  });

  it('shows what is new once and forgets it on "Got it"', async () => {
    const seen = calls();
    render(<WhatsNew update={view({ whatsNew: { version: '0.2.0', notes: { en: 'New' } } })} />);
    expect(screen.getByText('What’s new in version 0.2.0')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'dismiss_whats_new')).toBe(true);
    });
  });

  it('lets the player choose the update mode and check now', async () => {
    const seen = calls();
    const snapshot = snapshotFixture();
    render(<UpdateSettings snapshot={snapshot} />);
    expect(screen.getByRole('radio', { name: /Download and install/ })).toBeChecked();
    fireEvent.click(screen.getByRole('radio', { name: 'Only tell me' }));
    await waitFor(() => {
      expect(seen.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { updateMode: 'notify' } },
      });
    });
    fireEvent.click(screen.getByRole('button', { name: 'Check now' }));
    expect(await screen.findByText('You’re on the latest version.')).toBeVisible();
  });

  it('switches to beta and looks there at once', async () => {
    const seen = calls();
    const snapshot = snapshotFixture();
    const { rerender } = render(<UpdateSettings snapshot={snapshot} />);
    expect(screen.getByRole('radio', { name: 'Stable' })).toBeChecked();
    fireEvent.click(screen.getByRole('radio', { name: /Beta/ }));
    await waitFor(() => {
      expect(seen.find((c) => c.cmd === 'set_app_settings')?.args).toMatchObject({
        request: { payload: { updateChannel: 'beta' } },
      });
    });
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'check_for_update')).toBe(true);
    });
    rerender(
      <UpdateSettings
        snapshot={{ ...snapshot, settings: { ...snapshot.settings, updateChannel: 'beta' } }}
      />,
    );
    expect(screen.getByText(/Beta versions come/)).toBeVisible();
    fireEvent.click(screen.getByRole('radio', { name: 'Stable' }));
    rerender(<UpdateSettings snapshot={snapshot} />);
    expect(screen.getByText(/you’ll keep this version until a newer stable one/)).toBeVisible();
  });

  it('tells the player the launcher went back, and forgets it on "Got it"', async () => {
    const seen = calls();
    render(<WhatsNew update={view({ rolledBack: { failed: '0.3.0', version: '0.2.0' } })} />);
    expect(screen.getByText(/Version 0.3.0 didn’t start properly/)).toHaveTextContent(
      'went back to version 0.2.0',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Got it' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'dismiss_whats_new')).toBe(true);
    });
  });

  it('says where the update stands, and checks even when settings are read-only', async () => {
    const seen = calls();
    const snapshot = snapshotFixture();
    render(
      <UpdateSettings
        snapshot={{
          ...snapshot,
          appVersion: '0.1.9',
          settings: { ...snapshot.settings, writable: false },
          update: view({ phase: 'ready', version: '0.2.0' }),
        }}
      />,
    );
    expect(screen.getByRole('heading', { level: 3, name: 'Updates' })).toBeVisible();
    const status = screen.getByText(
      'You have version 0.1.9. Version 0.2.0 is downloaded and will install when you close the launcher.',
    );
    expect(status).toBeVisible();
    // A version found by a check is read out.
    expect(status).toHaveAttribute('role', 'status');
    // The choices cannot be written; looking for a version still works.
    expect(screen.getByRole('radio', { name: 'Only tell me' })).toBeDisabled();
    const check = screen.getByRole('button', { name: 'Check now' });
    expect(check).toBeEnabled();
    check.focus();
    fireEvent.click(check);
    // Checking keeps the button and its focus.
    expect(screen.getByRole('button', { name: 'Checking…' })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    expect(screen.getByRole('button', { name: 'Checking…' })).toHaveFocus();
    expect(screen.getByRole('button', { name: 'Checking…' })).toBeEnabled();
    // A second press while it looks asks nothing more.
    fireEvent.click(screen.getByRole('button', { name: 'Checking…' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Check now' })).toBeVisible();
    });
    expect(seen.filter((c) => c.cmd === 'check_for_update')).toHaveLength(1);
  });

  it('says when a build does not look for updates', () => {
    const snapshot = snapshotFixture();
    render(
      <UpdateSettings
        snapshot={{ ...snapshot, update: { ...snapshot.update, configured: false } }}
      />,
    );
    expect(
      screen.getByText('This version of the launcher doesn’t check for updates.'),
    ).toBeVisible();
  });

  it('says that an app store brings the updates of a phone it installed', () => {
    const snapshot = snapshotFixture();
    render(
      <UpdateSettings
        snapshot={{
          ...snapshot,
          update: { ...snapshot.update, configured: false, installKind: 'store' },
        }}
      />,
    );
    expect(
      screen.getByText('Updates come from the app store you installed the launcher from.'),
    ).toBeVisible();
  });

  it('auto-opens a mandatory update dialog on desktop unless a game is running', () => {
    calls();
    const { rerender } = render(
      <UpdateBadge update={view({ phase: 'available', mandatory: true })} inGame />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    rerender(<UpdateBadge update={view({ phase: 'available', mandatory: true })} inGame={false} />);
    expect(screen.getByRole('dialog', { name: 'Required update 0.2.0' })).toBeVisible();
    expect(screen.queryByText('This update is required.')).toBeNull();
  });

  it('shows a dismissible desktop UpdateReadyBar with one-click Restart', async () => {
    const seen = calls();
    render(<UpdateReadyBar update={view({ phase: 'ready', downloaded: 10, total: 10 })} />);
    expect(screen.getByText('Launcher 0.2.0 is ready')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Restart now' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'restart_to_update')).toBe(true);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Later' }));
    expect(screen.queryByText('Launcher 0.2.0 is ready')).toBeNull();
  });

  it('says that an update is ready although its want of room was put off', () => {
    calls();
    const space = { need: 172 * 1024 ** 2, free: 60 * 1024 ** 2, dataDisk: true, disk: 'C:' };
    const { rerender } = render(
      <UpdateReadyBar update={view({ phase: 'failed', error: 'storage', space })} />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Later' }));
    expect(screen.queryByRole('status')).toBeNull();
    rerender(<UpdateReadyBar update={view({ phase: 'ready', downloaded: 10, total: 10 })} />);
    expect(screen.getByText('Launcher 0.2.0 is ready')).toBeVisible();
  });

  it('tells a copy outside its install folder that it installs on a restart, not on close', () => {
    calls();
    render(
      <UpdateReadyBar
        update={view({ phase: 'ready', restartOnly: true, downloaded: 10, total: 10 })}
      />,
    );
    expect(screen.getByText('Downloaded. Restart the launcher to install it.')).toBeVisible();
    expect(screen.queryByText('Downloaded. Installs when you close the launcher.')).toBeNull();
  });

  it('asks about settings not saved yet before Restart now closes the launcher', async () => {
    const seen = calls();
    function Unsaved() {
      useUnsaved(true, { save: () => Promise.resolve(true), discard: () => undefined });
      return null;
    }
    render(
      <>
        <Unsaved />
        <LeaveDialog />
        <UpdateReadyBar update={view({ phase: 'ready', downloaded: 10, total: 10 })} />
      </>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Restart now' }));
    expect(await screen.findByRole('dialog')).toBeVisible();
    expect(seen.some((c) => c.cmd === 'restart_to_update')).toBe(false);
  });

  it('opens one update dialog from the banner and the badge together', async () => {
    calls();
    const ready = view({ phase: 'ready', mandatory: true, downloaded: 10, total: 10 });
    const { rerender } = render(
      <>
        <UpdateBadge update={ready} inGame />
        <UpdateReadyBar update={ready} />
      </>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    // The badge's own opening of a mandatory update finds that dialog open.
    rerender(
      <>
        <UpdateBadge update={ready} inGame={false} />
        <UpdateReadyBar update={ready} />
      </>,
    );
    await waitFor(() => {
      expect(screen.getAllByRole('dialog')).toHaveLength(1);
    });
  });

  it('offers Move to Applications inside UpdateDialog when macOS app is misplaced', async () => {
    const seen: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      seen.push({ cmd, args });
      if (cmd === 'move_to_applications') return 'opening';
      return null;
    });
    render(<UpdateBadge update={view({ phase: 'available', misplaced: 'diskImage' })} />);
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    expect(
      screen.getByText('Move the launcher to Applications so it can update itself.'),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Download' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Move to Applications' }));
    await waitFor(() => {
      expect(seen.some((c) => c.cmd === 'move_to_applications')).toBe(true);
    });
  });

  it('shows copyable terminal commands for .deb, .rpm, and Flatpak notice updates', () => {
    calls();
    const { unmount } = render(
      <UpdateBadge
        update={view({
          phase: 'notice',
          installKind: 'deb',
          downloadUrl: 'https://upd.lapi.sh/releases/0.2.0/x.deb',
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    expect(
      screen.getByText('sudo apt update && sudo apt install --only-upgrade fenek-launcher'),
    ).toBeVisible();
    expect(screen.getByRole('button', { name: 'Download package manually' })).toBeVisible();
    unmount();

    const rpm = render(
      <UpdateBadge
        update={view({
          phase: 'notice',
          installKind: 'rpm',
          downloadUrl: 'https://upd.lapi.sh/releases/0.2.0/x.rpm',
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    expect(screen.getByText('sudo dnf upgrade --refresh fenek-launcher')).toBeVisible();
    rpm.unmount();

    const zypper = render(
      <UpdateBadge
        update={view({
          phase: 'notice',
          installKind: 'zypper',
          downloadUrl: 'https://upd.lapi.sh/releases/0.2.0/x.rpm',
        })}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Version 0.2.0 is available' }));
    expect(
      screen.getByText('sudo zypper refresh && sudo zypper update fenek-launcher'),
    ).toBeVisible();
    zypper.unmount();

    render(
      <UpdateBadge
        update={view({
          phase: 'notice',
          installKind: 'flatpak',
          mandatory: true,
          downloadUrl: null,
        })}
      />,
    );
    // Mandatory Flatpak notice auto-opens immediately.
    expect(screen.getByText('flatpak update to.fenek.launcher')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Download package manually' })).toBeNull();
  });
});
