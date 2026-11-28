import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { describe, expect, it } from 'vitest';
import type { AddedToAppMenu, AppMenuOffer } from '../../lib/contracts';
import { AddToAppMenu } from './AddToAppMenu';

function serve(offer: AppMenuOffer | null, answers: AddedToAppMenu[]) {
  const calls: string[] = [];
  mockIPC((cmd) => {
    calls.push(cmd);
    if (cmd === 'app_menu') return offer;
    if (cmd === 'add_to_app_menu') return answers.shift() ?? 'added';
    return null;
  });
  return calls;
}

describe('AddToAppMenu', () => {
  it('says nothing when there is nothing to offer', async () => {
    const calls = serve(null, []);
    render(<AddToAppMenu />);
    await waitFor(() => {
      expect(calls).toContain('app_menu');
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('adds the launcher and closes', async () => {
    const calls = serve('ask', ['added']);
    render(<AddToAppMenu />);
    const dialog = await screen.findByRole('dialog', {
      name: 'Add the launcher to your app menu?',
    });
    expect(dialog).toHaveTextContent('It’s running from an AppImage file');
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).toBeNull();
    });
    expect(calls).toContain('add_to_app_menu');
    expect(calls).not.toContain('decline_app_menu');
  });

  it('says why adding failed and stays open', async () => {
    serve('ask', ['notOurs', 'failed']);
    render(<AddToAppMenu />);
    const add = await screen.findByRole('button', { name: 'Add' });
    fireEvent.click(add);
    expect(await screen.findByRole('alert')).toHaveTextContent('a shortcut from another app');
    fireEvent.click(add);
    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('Couldn’t add the launcher');
    });
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it("«Don't ask» declines for good, «Not now» only closes", async () => {
    const calls = serve('ask', []);
    const { unmount } = render(<AddToAppMenu />);
    fireEvent.click(await screen.findByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(calls).not.toContain('decline_app_menu');
    unmount();
    render(<AddToAppMenu />);
    fireEvent.click(await screen.findByRole('button', { name: "Don't ask" }));
    expect(screen.queryByRole('dialog')).toBeNull();
    await waitFor(() => {
      expect(calls).toContain('decline_app_menu');
    });
  });
});
