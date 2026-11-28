import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { AppPlace, MovedToApplications } from '../../lib/contracts';
import { MoveToApplications } from './MoveToApplications';

function serve(place: AppPlace | null, answers: MovedToApplications[]) {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    if (cmd === 'app_place') return place;
    if (cmd === 'move_to_applications') return answers.shift() ?? 'opening';
    return null;
  });
  return calls;
}

describe('MoveToApplications', () => {
  it('says nothing where the launcher belongs', async () => {
    const calls = serve(null, []);
    render(<MoveToApplications />);
    await waitFor(() => {
      expect(calls).toContain('app_place');
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('opened from the disk image, it offers to move and eject it', async () => {
    serve('diskImage', []);
    render(<MoveToApplications />);
    const dialog = await screen.findByRole('dialog', {
      name: 'Move the launcher to Applications?',
    });
    expect(dialog).toHaveTextContent('It’s running straight from the disk image');
    expect(dialog).toHaveTextContent('open it again and eject the disk image');
  });

  it('opened from a temporary folder, it does not speak of an image', async () => {
    serve('translocated', []);
    render(<MoveToApplications />);
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('macOS opened it from a temporary folder');
    expect(dialog).not.toHaveTextContent('eject');
  });

  it('says why a move failed, and «Not now» closes it', async () => {
    const calls = serve('diskImage', ['otherApp', 'busy']);
    render(<MoveToApplications />);
    const move = await screen.findByRole('button', { name: 'Move and open' });
    fireEvent.click(move);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'There’s already a different app with the same name in Applications.',
    );
    fireEvent.click(move);
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Close the game and the world first');
    });
    expect(calls.filter((c) => c === 'move_to_applications')).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('while the launcher in Applications opens, nothing more can be pressed', async () => {
    const calls = serve('diskImage', ['opening']);
    render(<MoveToApplications />);
    const move = await screen.findByRole('button', { name: 'Move and open' });
    fireEvent.click(move);
    await waitFor(() => {
      expect(move).toHaveAttribute('aria-disabled', 'true');
    });
    fireEvent.click(move);
    fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(screen.getByRole('dialog')).toBeVisible();
    expect(calls.filter((c) => c === 'move_to_applications')).toHaveLength(1);
  });
});
