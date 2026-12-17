import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { LeaveAppPlace, LeavePreview } from '../../lib/contracts';
import { LeaveComputer } from './LeaveComputer';

function backend(place: LeaveAppPlace, erasable = true) {
  const calls: string[] = [];
  const preview: LeavePreview = {
    place,
    dataPath: '/home/alex/.local/share/FenekData',
    dataBytes: 2 * 1024 * 1024 * 1024,
    dataErasable: erasable,
  };
  mockIPC((cmd) => {
    calls.push(cmd);
    if (cmd === 'leave_preview') return preview;
    if (cmd === 'leave_computer') return { place, erasing: erasable };
    return null;
  });
  return calls;
}

describe('LeaveComputer', () => {
  it('asks, removes, and says how the application itself goes', async () => {
    const calls = backend({ kind: 'package', command: 'sudo zypper remove fenek-launcher' });
    render(<LeaveComputer busy={false} />);
    const panel = await screen.findByRole('region', {
      name: 'Uninstall the launcher from this computer',
    });
    await waitFor(() => {
      expect(panel).toHaveTextContent(/2\.0 GiB in \/home\/alex\/\.local\/share\/FenekData/);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Remove the launcher…' }));
    // Nothing goes before the answer.
    expect(calls).not.toContain('leave_computer');
    const question = screen.getByRole('alertdialog');
    fireEvent.click(within(question).getByRole('button', { name: 'Remove' }));
    const done = await screen.findByRole('dialog', { name: 'Launcher almost removed' });
    expect(within(done).getByText(/Account sign-ins, launch at startup,/)).toBeVisible();
    expect(within(done).getByText('sudo zypper remove fenek-launcher')).toBeVisible();
    fireEvent.click(within(done).getByRole('button', { name: 'Quit the launcher' }));
    expect(calls).toContain('leave_quit');
  });

  it('keeps a data folder that is not the launcher’s own and names it', async () => {
    backend({ kind: 'macApp', path: '/Applications/Fenek Launcher.app' }, false);
    render(<LeaveComputer busy={false} />);
    const panel = await screen.findByRole('region', {
      name: 'Uninstall the launcher from this computer',
    });
    await waitFor(() => {
      expect(panel).toHaveTextContent(/FenekData isn’t the launcher’s, so it won’t be deleted/);
    });
    fireEvent.click(screen.getByRole('button', { name: 'Remove the launcher…' }));
    fireEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Remove' }),
    );
    const done = await screen.findByRole('dialog');
    expect(within(done).queryByText(/erased as soon as/)).toBeNull();
    expect(done).toHaveTextContent('Then drag /Applications/Fenek Launcher.app to the Trash.');
  });

  it('opens the uninstaller on Windows without a question of its own', async () => {
    const calls = backend({ kind: 'uninstaller' });
    render(<LeaveComputer busy={false} />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open the uninstaller' }));
    expect(await screen.findByText(/The uninstaller is open/)).toBeVisible();
    expect(calls).toContain('leave_computer');
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('waits while a game or other work runs', async () => {
    backend({ kind: 'appImage', path: '/home/alex/Fenek.AppImage' });
    render(<LeaveComputer busy />);
    const panel = await screen.findByRole('region', {
      name: 'Uninstall the launcher from this computer',
    });
    await waitFor(() => {
      expect(panel).toHaveTextContent(/2\.0 GiB/);
    });
    expect(screen.getByRole('button', { name: 'Remove the launcher…' })).toBeDisabled();
    expect(screen.getByText('Wait for the game or the current task to finish.')).toBeVisible();
  });
});
